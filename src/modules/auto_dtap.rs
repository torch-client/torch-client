use std::sync::Mutex;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::inventory::Inventory;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::ItemKind;

use super::crystal_aura::{
    self, BLOCK_REACH, CrystalReplace, ENTITY_REACH, Me, Rules, Scene, agreed_click, agreed_place,
    judged, most_central, sees_box,
};
use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::hotbar::{Restore, held_or_first};
use super::place::{self, Click, Fired, Want};
use super::registry::{Id, auto_dtap as setting};
use super::sent::Look;
use super::turn::{Shape, SilentTurn};
use super::{Edge, Phase, Store, delay_ticks, roll_range, store};
use crate::play::interaction::{is_using_item, module_use_on, module_use_on_after_attack};
use crate::session::{InteractionHand, SharedMutex};
use crate::util::combat::CRYSTAL_POWER;

const COOLDOWN: i64 = 10;
const TIMEOUT: i64 = 40;
const ANSWER: i64 = 4;
const RANGE: f64 = 8.0;

static EDGE: Edge = Edge::new(Id::AutoDtap);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

#[derive(Clone, Copy)]
struct Job {
    target: i32,
    pending: bool,
    second: bool,
    until: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Crystal(i32),
    Block(BlockPos),
}

struct Run {
    job: Option<Job>,
    window: Option<(i32, i64)>,
    aim: Option<[f64; 3]>,
    spot: Option<Spot>,
    silent: SilentTurn,
    turn: f32,
    next_place: i64,
    next_break: i64,
    placed: Option<(BlockPos, i64)>,
    hit: Option<(i32, i64)>,
    restore: Option<Restore>,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        window: None,
        aim: None,
        spot: None,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        next_place: 0,
        next_break: 0,
        placed: None,
        hit: None,
        restore: None,
        feedback: Feedback::NEW,
    };

    fn face(&mut self, s: &Store, spot: Spot, aim: Option<[f64; 3]>, lands: bool) {
        if self.spot != Some(spot) {
            self.turn = roll_range(s.range(setting::TURN));
            self.spot = Some(spot);
        }
        if aim.is_some() && (!lands || self.aim.is_none()) {
            self.aim = aim;
        }
    }

    fn take(&mut self, bot: &Client, selected: u8, slot: Option<u8>, now: i64) -> InteractionHand {
        let Some(slot) = slot else {
            return InteractionHand::Off;
        };
        if slot != selected {
            Restore::take(&mut self.restore, bot, selected, slot, now);
        }
        InteractionHand::Main
    }
}

fn opened(window: Option<(i32, i64)>, id: i32, at: i64) -> (i32, i64) {
    window
        .filter(|&(of, since)| of == id && at - since < COOLDOWN)
        .unwrap_or((id, at))
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoDtap)
}

pub fn masks_use() -> bool {
    enabled() && !is_using_item() && RUN.lock().unwrap().restore.is_some()
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let (aim, rate) = (run.aim, run.turn);
    run.silent.toward_shaped(
        bot,
        Look { yaw, pitch },
        flags,
        aim,
        rate,
        store().flag(setting::MOVE_FIX),
        Shape::Capped,
    )
}

pub fn observe(bot: &Client, target: AzEntity) {
    if !enabled() {
        return;
    }
    let Ok(id) = bot
        .entity_component::<MinecraftEntityId>(target)
        .map(|id| id.0)
    else {
        return;
    };
    let now = crate::client::tracking::client_ticks();
    let mut run = RUN.lock().unwrap();
    match &mut run.job {
        Some(job) if job.target == id => job.pending = true,
        Some(_) => {}
        None => {
            run.job = Some(Job {
                target: id,
                pending: true,
                second: false,
                until: now + TIMEOUT,
            })
        }
    }
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            return;
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    if let Some(job) = run.job.take() {
        run.job = step(bot, shared, s, run, job, now);
    }
    if run.job.is_none() {
        run.aim = None;
        run.spot = None;
        run.placed = None;
        if !is_using_item() {
            Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
        }
    }
}

enum Plan {
    Wait,
    Break {
        id: i32,
        entity: AzEntity,
        base: BlockPos,
        aim: Option<[f64; 3]>,
        seen: bool,
        follow: Option<BlockHitResult>,
    },
    Crystal {
        base: BlockPos,
        aim: [f64; 3],
        click: Option<BlockHitResult>,
    },
    Obsidian {
        cell: BlockPos,
        slot: u8,
        click: Click,
        ready: bool,
    },
}

fn step(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    mut job: Job,
    now: i64,
) -> Option<Job> {
    let feedback = s.flag(setting::FEEDBACK);
    if job.pending {
        if bot.component::<AttackQueued>().is_ok()
            || crate::play::module_hooks::criticals::holding(bot)
        {
            return (now < job.until).then_some(job);
        }
        job.pending = false;
        run.window = Some(opened(run.window, job.target, now - 1));
    }
    if now >= job.until {
        if feedback && !job.second {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.auto_dtap.no_spot"));
        }
        return None;
    }
    if super::freecam::active()
        || is_using_item()
        || crate::play::riding::hands_busy()
        || bot.is_mining()
        || hands::taken(Owner::Dtap, now, hands::ANY)
    {
        run.aim = None;
        return Some(job);
    }
    let me = Me::read(bot, shared)?;
    let Some((crystals, _)) = super::throws::find(bot, me.selected, ItemKind::EndCrystal) else {
        if feedback {
            run.feedback.once(
                shared,
                now,
                crate::lang::tr!("modmsg.auto_dtap.no_crystals"),
            );
        }
        return None;
    };
    let obsidian = obsidian(bot, me.selected);
    let rules = Rules {
        power: CRYSTAL_POWER,
        self_power: CRYSTAL_POWER,
        target_range: RANGE,
        min_damage: s.num(setting::MIN_DAMAGE),
        max_self: s.num(setting::MAX_SELF),
        anti_suicide: s.flag(setting::ANTI_SUICIDE),
        face: None,
        difficulty: crystal_aura::difficulty(true),
    };
    let (place_reach, break_reach) = (f64::from(BLOCK_REACH), f64::from(ENTITY_REACH));
    let mut scene = Scene::gather(bot, &me, &rules, place_reach);
    scene.targets.retain(|t| t.id == job.target);
    if scene.targets.is_empty() {
        return None;
    }
    hands::commit(Owner::Dtap, now);

    let answer = super::auto_web::ping_ticks(bot) + ANSWER;
    let replace = s.choice(setting::REPLACE);
    let plan = {
        let gone = |id: i32| {
            run.hit
                .is_some_and(|(hit, at)| hit == id && now - at < answer)
        };
        let cleared = |id: i32| replace != CrystalReplace::Legit && gone(id);
        let views = judged(bot, shared);
        let world = bot.world().ok()?;
        let w = world.read();
        if let Some((c, aim)) = scene.best_crystal(&w, &me, &rules, break_reach, false, gone, None)
        {
            let seen = views.as_ref().is_some_and(|v| {
                v.iter().all(|&(eye, look)| {
                    sees_box(&w, eye, look, break_reach, c.body.min, c.body.max)
                })
            });
            let base = c.cell().down(1);
            let in_hand = crystals.is_none_or(|slot| slot == me.selected);
            let follow = views
                .as_ref()
                .filter(|_| replace == CrystalReplace::SameTick && in_hand && !job.second)
                .and_then(|v| agreed_click(&w, v, base, place_reach));
            Plan::Break {
                id: c.id,
                entity: c.entity,
                base,
                aim,
                seen,
                follow,
            }
        } else if run.placed.is_some_and(|(_, at)| now - at < answer) {
            Plan::Wait
        } else if let Some((base, aim)) = scene.best_base(
            &w,
            &me,
            &rules,
            place_reach,
            false,
            Some(break_reach),
            cleared,
            None,
        ) {
            Plan::Crystal {
                base,
                aim,
                click: views
                    .as_ref()
                    .and_then(|v| agreed_click(&w, v, base, place_reach)),
            }
        } else if let Some((slot, stack)) = &obsidian
            && !scene.crystals.iter().any(|c| gone(c.id))
        {
            let kept = match run.spot {
                Some(Spot::Block(cell)) => Some(cell),
                _ => None,
            };
            scene
                .best_cell(
                    &w,
                    &me,
                    &rules,
                    place_reach,
                    false,
                    Some(break_reach),
                    cleared,
                    stack,
                    kept,
                )
                .and_then(|(cell, clicks)| {
                    let ready = views
                        .as_ref()
                        .is_some_and(|v| agreed_place(&w, v, &clicks, place_reach));
                    Some(Plan::Obsidian {
                        cell,
                        slot: *slot,
                        click: most_central(clicks)?,
                        ready,
                    })
                })
                .unwrap_or(Plan::Wait)
        } else {
            Plan::Wait
        }
    };

    match plan {
        Plan::Wait => {}
        Plan::Break {
            id,
            entity,
            base,
            aim,
            seen,
            follow,
        } => {
            run.face(s, Spot::Crystal(id), aim, seen);
            let gap = s.num(setting::GAP).round() as i64;
            let early = job.second
                && run
                    .window
                    .is_some_and(|(of, since)| of == job.target && now - since < gap);
            if !seen || early || now < run.next_break || bot.component::<AttackQueued>().is_ok() {
                return Some(job);
            }
            super::auto_mace::queue_attack(bot, shared, entity);
            hands::acted(Owner::Dtap);
            if job.second {
                return None;
            }
            run.hit = Some((id, now));
            run.placed = None;
            run.window = Some(opened(run.window, job.target, now));
            job.second = true;
            job.until = now + TIMEOUT;
            if let Some(hit) = follow
                && now >= run.next_place
            {
                let hand = run.take(bot, me.selected, crystals, now);
                module_use_on_after_attack(bot, shared, &hit, hand);
                placed(run, s, base, now);
            }
        }
        Plan::Crystal { base, aim, click } => {
            run.face(s, Spot::Block(base), Some(aim), click.is_some());
            if let Some(hit) = click
                && now >= run.next_place
            {
                let hand = run.take(bot, me.selected, crystals, now);
                module_use_on(bot, shared, &hit, hand);
                placed(run, s, base, now);
            }
        }
        Plan::Obsidian {
            cell,
            slot,
            click,
            ready,
        } => {
            let at = click.hit.location;
            run.face(s, Spot::Block(cell), Some([at.x, at.y, at.z]), ready);
            if ready && now >= run.next_place {
                run.take(bot, me.selected, Some(slot), now);
                if place::fire(bot, shared, &Want { cell, state: None }, place_reach)
                    != Fired::NotAimed
                {
                    hands::acted(Owner::Dtap);
                    run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
                }
            }
        }
    }
    Some(job)
}

fn placed(run: &mut Run, s: &Store, base: BlockPos, now: i64) {
    hands::acted(Owner::Dtap);
    run.placed = Some((base, now));
    run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
    run.next_break = now + delay_ticks(s.range(setting::BREAK_DELAY));
}

fn obsidian(bot: &Client, selected: u8) -> Option<(u8, ItemStack)> {
    let inv = bot.component::<Inventory>().ok()?;
    let menu = &inv.inventory_menu;
    let stack = |i: u8| {
        menu.slot(InteractionHand::Main.menu_slot(i))
            .filter(|st| st.kind() == ItemKind::Obsidian)
    };
    let slot = held_or_first(selected, |i| stack(i).is_some())?;
    Some((slot, stack(slot)?.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hit_inside_the_window_does_not_open_it_again() {
        let melee = opened(None, 7, 100);
        assert_eq!(melee, (7, 100));
        assert_eq!(opened(Some(melee), 7, 109), (7, 100));
        assert_eq!(opened(Some(melee), 7, 110), (7, 110));
        assert_eq!(opened(Some(melee), 8, 101), (8, 101));
    }
}
