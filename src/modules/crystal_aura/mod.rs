mod search;

pub(in crate::modules) use search::{Body, Rules, Scene, click_on, difficulty, face_point};
pub(crate) use search::{aim_in_reach, sees_box};

use std::sync::Mutex;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::entity::inventory::Inventory;
use azalea::entity::{LookDirection, Physics};
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_inventory::components::EquipmentSlotGroup as Group;
use azalea_registry::builtin::ItemKind;

use self::search::{Crystal, NoBase, look_hit, top_click};
use super::feedback::Feedback;
use super::hotbar::{Restore, held_or_first};
use super::outline::{Outline, block_box};
use super::place::{self, Click, Fired, Want};
use super::registry::{Id, crystal_aura as setting, options};
use super::sent::{Look, look_at, sent_view};
use super::turn::{Shape, SilentTurn};
use super::{Edge, Phase, Store, delay_ticks, roll, store, turn};
use crate::play::interaction::{module_use_on, select_hotbar_slot};
use crate::session::{InteractionHand, SharedMutex};
use crate::util::combat::{self, CRYSTAL_POWER, Defense, Worn};

options! {
    pub enum CrystalSwitch {
        Normal = "Normal",
        Silent = "Silent",
        Off = "Off",
    }
}

options! {
    pub enum CrystalReplace {
        Legit = "Legit",
        Fast = "Fast",
        SameTick = "Same tick",
    }
}

pub(crate) const BLOCK_REACH: f32 = 4.5;
pub(crate) const ENTITY_REACH: f32 = 3.0;
const RETRY_TICKS: i64 = 4;
const OWN_TICKS: i64 = 20;
pub(super) const WHY_TICKS: i64 = 20;
const OWNER: &str = "crystal_aura";
const BOX_ARGB: u32 = 0x2DFF_FFFF;

static EDGE: Edge = Edge::new(Id::CrystalAura);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    aim: Option<[f64; 3]>,
    spot: Option<Spot>,
    silent: SilentTurn,
    turn: f32,
    next_place: i64,
    next_break: i64,
    restore: Option<Restore>,
    hits: Vec<Hit>,
    placed: Vec<(BlockPos, i64)>,
    base: Option<BlockPos>,
    outline: Outline,
    feedback: Feedback,
    next_why: i64,
}

impl Run {
    const IDLE: Run = Run {
        aim: None,
        spot: None,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        next_place: 0,
        next_break: 0,
        restore: None,
        hits: Vec::new(),
        placed: Vec::new(),
        base: None,
        outline: Outline::new(OWNER, false),
        feedback: Feedback::NEW,
        next_why: 0,
    };
}

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Base(BlockPos),
    Crystal(i32),
    Cell(BlockPos),
}

struct Hit {
    id: i32,
    count: u8,
    at: i64,
}

#[derive(Clone, Copy)]
enum Hand {
    Held,
    Off,
    Slot(u8),
}

pub(super) struct Me {
    pub eye: [f64; 3],
    pub body: Body,
    pub health: f32,
    pub defense: Defense,
    pub selected: u8,
    pub invulnerable: bool,
}

struct Held {
    crystals: Option<Hand>,
    obsidian: Option<(u8, ItemStack)>,
    weapon: Option<u8>,
    weak: bool,
}

enum Plan {
    Idle,
    Break {
        crystal: Crystal,
        aim: Option<[f64; 3]>,
        seen: bool,
        follow: Option<(
            BlockPos,
            azalea_core::hit_result::BlockHitResult,
            InteractionHand,
        )>,
    },
    Place {
        base: BlockPos,
        aim: [f64; 3],
        click: Option<azalea_core::hit_result::BlockHitResult>,
    },
    Obsidian {
        cell: BlockPos,
        slot: u8,
        click: Click,
        ready: bool,
    },
}

pub fn enabled() -> bool {
    store().enabled(Id::CrystalAura)
}

pub fn busy() -> bool {
    if !enabled() {
        return false;
    }
    let now = crate::client::tracking::client_ticks();
    let run = RUN.lock().unwrap();
    now < run.next_place || now < run.next_break
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let want = match run.aim {
        Some(aim) => {
            let Ok(eye) = bot.eye_position() else {
                run.silent.drop_out();
                return None;
            };
            Some(look_at([eye.x, eye.y, eye.z], aim))
        }
        None => None,
    };
    let rate = run.turn;
    let next = run
        .silent
        .next(bot, Look { yaw, pitch }, want, rate, Shape::Eased)?;
    Some((
        next.yaw,
        next.pitch,
        turn::walk_keys(flags, yaw, next.yaw, store().flag(setting::MOVE_FIX)),
    ))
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
    let mut run = RUN.lock().unwrap();
    let busy = act(bot, shared, s, &mut run, now);

    if !busy {
        Restore::release(&mut run.restore, bot, now, true);
    }

    let base = if s.flag(setting::RENDER) {
        run.base
    } else {
        None
    };
    run.outline.show(base.map(block_box), BOX_ARGB);
}

fn act(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) -> bool {
    let strict = s.flag(setting::STRICT);
    run.base = None;
    let Some((me, held)) = me(bot, shared, s) else {
        idle(run);
        return false;
    };
    let cap = |v: f32, limit: f32| (if strict { v.min(limit) } else { v }) as f64;
    let place_reach = cap(s.num(setting::PLACE_RANGE), BLOCK_REACH);
    let break_reach = cap(s.num(setting::BREAK_RANGE), ENTITY_REACH);
    let rules = Rules {
        power: CRYSTAL_POWER,
        self_power: CRYSTAL_POWER,
        target_range: s.num(setting::TARGET_RANGE) as f64,
        min_damage: s.num(setting::MIN_DAMAGE),
        max_self: s.num(setting::MAX_SELF),
        anti_suicide: s.flag(setting::ANTI_SUICIDE),
        face: s
            .flag(setting::FACE_PLACE)
            .then(|| (s.num(setting::FACE_HEALTH), s.num(setting::FACE_DURABILITY))),
        difficulty: difficulty(s.flag(setting::IGNORE_PEACEFUL)),
    };

    let scene = Scene::gather(bot, &me, &rules, place_reach.max(break_reach));
    run.hits
        .retain(|h| scene.crystals.iter().any(|c| c.id == h.id));
    run.placed.retain(|&(_, at)| now - at < OWN_TICKS);
    let feedback = s.flag(setting::FEEDBACK);
    if scene.targets.is_empty() {
        idle(run);
        if feedback {
            let line =
                crate::lang::trf!("modmsg.blast.no_target", "CrystalAura", rules.target_range);
            run.feedback.once(shared, now, line);
        }
        return false;
    }

    let asking = feedback && now >= run.next_why;
    let mut why: Option<String> = None;
    let plan = {
        let attempts = s.num(setting::ATTEMPTS) as u8;
        let hits = &run.hits;
        let replace = s.choice(setting::REPLACE);
        let gone = |id: i32| hits.iter().any(|h| h.id == id && now - h.at < RETRY_TICKS);
        let spent = |id: i32| gone(id) || hits.iter().any(|h| h.id == id && h.count >= attempts);
        let cleared = |id: i32| replace != CrystalReplace::Legit && gone(id);
        let views = if strict { judged(bot, shared) } else { None };
        let Ok(world) = bot.world() else {
            return false;
        };
        let w = world.read();
        let crystal = if s.flag(setting::BREAK) {
            scene.best_crystal(&w, &me, &rules, break_reach, !strict, &spent)
        } else {
            None
        };
        match crystal {
            Some((c, aim)) => {
                let seen = !strict
                    || views.as_ref().is_some_and(|v| {
                        v.iter().all(|&(eye, look)| {
                            sees_box(&w, eye, look, break_reach, c.body.min, c.body.max)
                        })
                    });
                let hand = match held.crystals {
                    Some(Hand::Off) => Some(InteractionHand::Off),
                    Some(Hand::Held) if !(held.weak && s.flag(setting::ANTI_WEAKNESS)) => {
                        Some(InteractionHand::Main)
                    }
                    _ => None,
                };
                let follow = hand
                    .filter(|_| replace == CrystalReplace::SameTick && s.flag(setting::PLACE))
                    .and_then(|hand| {
                        let reach = Some(break_reach);
                        let free = |id: i32| id == c.id || cleared(id);
                        let (base, _, _) =
                            scene.best_base(&w, &me, &rules, place_reach, !strict, reach, free)?;
                        let click = if strict {
                            views
                                .as_ref()
                                .and_then(|v| agreed_click(&w, v, base, place_reach))?
                        } else {
                            top_click(base)
                        };
                        Some((base, click, hand))
                    });
                Plan::Break {
                    crystal: c,
                    aim,
                    seen,
                    follow,
                }
            }
            None if s.flag(setting::PLACE) && held.crystals.is_some() => {
                let reach = s.flag(setting::BREAK).then_some(break_reach);
                let base = scene.best_base(&w, &me, &rules, place_reach, !strict, reach, &cleared);
                let clearing = hits.iter().any(|h| now - h.at < OWN_TICKS);
                let cell = match &held.obsidian {
                    Some((slot, stack)) if base.is_none() && !clearing => {
                        let kept = match run.spot {
                            Some(Spot::Cell(c)) => Some(c),
                            _ => None,
                        };
                        scene
                            .best_cell(
                                &w,
                                &me,
                                &rules,
                                place_reach,
                                !strict,
                                reach,
                                &cleared,
                                stack,
                                kept,
                            )
                            .and_then(|(cell, clicks)| {
                                let ready = !strict
                                    || views
                                        .as_ref()
                                        .is_some_and(|v| agreed_place(&w, v, &clicks, place_reach));
                                Some(Plan::Obsidian {
                                    cell,
                                    slot: *slot,
                                    click: most_central(clicks)?,
                                    ready,
                                })
                            })
                    }
                    _ => None,
                };
                match (base, cell) {
                    (Some((base, aim, _)), _) => {
                        let click = if strict {
                            views
                                .as_ref()
                                .and_then(|v| agreed_click(&w, v, base, place_reach))
                        } else {
                            Some(top_click(base))
                        };
                        Plan::Place { base, aim, click }
                    }
                    (None, Some(fill)) => fill,
                    (None, None) => {
                        if asking {
                            why = scene
                                .no_base(&w, &me, &rules, place_reach, !strict, reach, &cleared)
                                .map(|n| match n {
                                    NoBase::None
                                        if s.flag(setting::OBSIDIAN) && held.obsidian.is_none() =>
                                    {
                                        crate::lang::tr!("modmsg.crystal_aura.no_obsidian")
                                            .to_string()
                                    }
                                    NoBase::None => {
                                        crate::lang::tr!("modmsg.crystal_aura.no_base").to_string()
                                    }
                                    NoBase::Blocked => {
                                        crate::lang::tr!("modmsg.crystal_aura.blocked").to_string()
                                    }
                                    NoBase::Hidden => {
                                        crate::lang::tr!("modmsg.crystal_aura.hidden").to_string()
                                    }
                                    NoBase::Blast(b) => b.line("CrystalAura", &rules),
                                });
                        }
                        Plan::Idle
                    }
                }
            }
            None => {
                if asking && s.flag(setting::PLACE) {
                    why = Some(crate::lang::tr!("modmsg.crystal_aura.no_crystals").to_string());
                }
                Plan::Idle
            }
        }
    };

    match plan {
        Plan::Idle => {
            idle(run);
            if asking {
                run.next_why = now + WHY_TICKS;
                if let Some(line) = why {
                    run.feedback.status(shared, now, line);
                }
            }
            false
        }
        Plan::Break {
            crystal: c,
            aim,
            seen,
            follow,
        } => {
            face(run, s, Spot::Crystal(c.id), aim);
            let own =
                s.flag(setting::FAST_BREAK) && run.placed.iter().any(|&(cell, _)| cell == c.cell());
            if now < run.next_break && !own {
                return true;
            }
            if bot.component::<AttackQueued>().is_ok() {
                return true;
            }
            if !seen {
                return true;
            }
            if held.weak && s.flag(setting::ANTI_WEAKNESS) {
                match held.weapon {
                    Some(slot) if slot != me.selected => {
                        Restore::take(&mut run.restore, bot, me.selected, slot, now)
                    }
                    Some(_) => {}
                    None => return true,
                }
            }
            bot.ecs
                .write()
                .entity_mut(bot.entity)
                .insert(AttackQueued { target: c.entity });
            crate::play::interaction::swing_attack(bot, shared);
            crate::play::interaction::note_entity_attack(bot);
            match run.hits.iter_mut().find(|h| h.id == c.id) {
                Some(h) => {
                    h.count = h.count.saturating_add(1);
                    h.at = now;
                }
                None => run.hits.push(Hit {
                    id: c.id,
                    count: 1,
                    at: now,
                }),
            }
            run.placed.retain(|&(cell, _)| cell != c.cell());
            run.next_break = now + delay_ticks(s.range(setting::BREAK_DELAY));
            if let Some((base, hit, hand)) = follow
                && now >= run.next_place
            {
                run.base = Some(base);
                crate::play::interaction::module_use_on_after_attack(bot, shared, &hit, hand);
                run.placed.push((base.up(1), now));
                run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
            }
            true
        }
        Plan::Place { base, aim, click } => {
            run.base = Some(base);
            face(run, s, Spot::Base(base), Some(aim));
            if now < run.next_place {
                return true;
            }
            let Some(hit) = click else {
                return true;
            };
            let silent = s.choice(setting::SWITCH) == CrystalSwitch::Silent;
            let hand = match held.crystals {
                Some(Hand::Held) => InteractionHand::Main,
                Some(Hand::Off) => InteractionHand::Off,
                Some(Hand::Slot(slot)) => {
                    if silent {
                        Restore::take(&mut run.restore, bot, me.selected, slot, now);
                    } else {
                        select_hotbar_slot(bot, slot);
                    }
                    InteractionHand::Main
                }
                None => return false,
            };
            module_use_on(bot, shared, &hit, hand);
            if !strict
                && silent
                && let Some(r) = run.restore.take()
            {
                r.put_back(bot);
            }
            run.placed.push((base.up(1), now));
            run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
            true
        }
        Plan::Obsidian {
            cell,
            slot,
            click,
            ready,
        } => {
            run.base = Some(cell);
            let at = click.hit.location;
            face(run, s, Spot::Cell(cell), Some([at.x, at.y, at.z]));
            if now < run.next_place || !ready {
                return true;
            }
            let silent = s.choice(setting::SWITCH) == CrystalSwitch::Silent;
            if slot != me.selected {
                if silent {
                    Restore::take(&mut run.restore, bot, me.selected, slot, now);
                } else {
                    select_hotbar_slot(bot, slot);
                }
            }
            let want = Want { cell, state: None };
            let fired = if strict {
                place::fire(bot, shared, &want, place_reach)
            } else {
                place::fire_at(bot, shared, &want, &click.hit)
            };
            if !strict
                && silent
                && let Some(r) = run.restore.take()
            {
                r.put_back(bot);
            }
            if fired != Fired::NotAimed {
                run.next_place = now + delay_ticks(s.range(setting::PLACE_DELAY));
            }
            true
        }
    }
}

fn idle(run: &mut Run) {
    run.aim = None;
    run.spot = None;
}

fn face(run: &mut Run, s: &Store, spot: Spot, aim: Option<[f64; 3]>) {
    if run.spot != Some(spot) {
        let (lo, hi) = s.range(setting::TURN);
        run.turn = roll(lo, hi);
        run.spot = Some(spot);
    }
    if aim.is_some() {
        run.aim = aim;
    }
}

fn judged(bot: &Client, shared: &SharedMutex) -> Option<[([f64; 3], Look); 4]> {
    let (last_eye, last) = sent_view(bot)?;
    let next = {
        let l = bot.component::<LookDirection>().ok()?;
        Look {
            yaw: l.y_rot(),
            pitch: l.x_rot(),
        }
    };
    let eye = bot.eye_position().ok()?;
    let (v, ground) = {
        let p = bot.component::<Physics>().ok()?;
        (p.velocity, p.on_ground())
    };
    let jump = shared.lock().unwrap().move_flags & crate::session::MOVE_JUMP != 0;
    let dy = match (ground, jump) {
        (true, true) => 0.42,
        (true, false) => v.y.max(0.0),
        (false, _) => v.y,
    };
    let moved = [eye.x + v.x, eye.y + dy, eye.z + v.z];
    Some([
        (last_eye, last),
        (moved, last),
        (last_eye, next),
        (moved, next),
    ])
}

fn agreed_click(
    w: &azalea_world::World,
    views: &[([f64; 3], Look); 4],
    base: BlockPos,
    reach: f64,
) -> Option<azalea_core::hit_result::BlockHitResult> {
    let (eye, look) = views[0];
    let hit = click_on(w, eye, look, base, reach)?;
    views[1..]
        .iter()
        .all(|&(eye, look)| {
            click_on(w, eye, look, base, reach).is_some_and(|h| h.direction == hit.direction)
        })
        .then_some(hit)
}

fn agreed_place(
    w: &azalea_world::World,
    views: &[([f64; 3], Look); 4],
    clicks: &[Click],
    reach: f64,
) -> bool {
    let (eye, look) = views[0];
    let Some(hit) = look_hit(w, eye, look, reach) else {
        return false;
    };
    clicks
        .iter()
        .any(|c| c.hit.block_pos == hit.block_pos && c.hit.direction == hit.direction)
        && views[1..].iter().all(|&(eye, look)| {
            click_on(w, eye, look, hit.block_pos, reach)
                .is_some_and(|h| h.direction == hit.direction)
        })
}

fn most_central(clicks: Vec<Click>) -> Option<Click> {
    let off = |c: &Click| {
        let (p, b) = (c.hit.location, c.hit.block_pos);
        super::sent::distance(
            [p.x, p.y, p.z],
            [
                f64::from(b.x) + 0.5,
                f64::from(b.y) + 0.5,
                f64::from(b.z) + 0.5,
            ],
        )
    };
    clicks.into_iter().min_by(|a, b| off(a).total_cmp(&off(b)))
}

fn me(bot: &Client, shared: &SharedMutex, s: &Store) -> Option<(Me, Held)> {
    if super::escape_web::busy() {
        return None;
    }
    if s.flag(setting::PAUSE_EAT) && crate::play::interaction::is_using_item() {
        return None;
    }
    let me = Me::read(bot, shared)?;
    let selected = me.selected;
    let (weak, hotbar_crystals, hotbar_obsidian, weapon) = {
        let st = shared.lock().unwrap();
        let effects = &st.session.active_effects;
        let level =
            |id: &str| crate::play::mob_effects::find(effects, id).map_or(0, |e| e.amplifier + 1);
        let weak = 1 + 3 * level("strength") - 4 * level("weakness") <= 0;
        let item = |i: u8| {
            st.session
                .hotbar
                .get(i as usize)
                .map_or("", |stack| stack.item)
        };
        let is_crystal = |i: u8| item(i) == "end_crystal";
        let crystals = held_or_first(selected, is_crystal);
        let is_weapon = |i: u8| super::triggerbot::is_weapon(item(i));
        let weapon = held_or_first(selected, is_weapon);
        let obsidian = held_or_first(selected, |i| item(i) == "obsidian").filter(|&i| {
            s.flag(setting::OBSIDIAN)
                && (i == selected || s.choice(setting::SWITCH) != CrystalSwitch::Off)
        });
        (weak, crystals, obsidian, weapon)
    };
    let (offhand, obsidian) = {
        let inv = bot.component::<Inventory>().ok()?;
        let menu = &inv.inventory_menu;
        let offhand = menu
            .slot(45)
            .is_some_and(|st| st.kind() == ItemKind::EndCrystal);
        let obsidian = hotbar_obsidian
            .and_then(|i| Some((i, menu.slot(InteractionHand::Main.menu_slot(i))?.clone())));
        (offhand, obsidian)
    };
    let crystals = match hotbar_crystals {
        Some(i) if i == selected => Some(Hand::Held),
        _ if offhand => Some(Hand::Off),
        Some(i) if s.choice(setting::SWITCH) != CrystalSwitch::Off => Some(Hand::Slot(i)),
        _ => None,
    };
    Some((
        me,
        Held {
            crystals,
            obsidian,
            weapon,
            weak,
        },
    ))
}

impl Me {
    pub fn blast(&self, rules: &Rules, center: [f64; 3], exposure: f32) -> f32 {
        if self.invulnerable {
            return 0.0;
        }
        let difficulty = crate::client::tracking::difficulty();
        combat::explosion(
            rules.self_power,
            center,
            self.body.feet,
            exposure,
            &self.defense,
            difficulty,
        )
    }

    pub fn safe(&self, rules: &Rules, damage: f32) -> bool {
        damage <= rules.max_self && !(rules.anti_suicide && damage >= self.health)
    }

    pub fn read(bot: &Client, shared: &SharedMutex) -> Option<Me> {
        let (health, resistance, selected, invulnerable) = {
            let st = shared.lock().unwrap();
            if super::hands_off(&st) {
                return None;
            }
            let effects = &st.session.active_effects;
            let resistance =
                crate::play::mob_effects::find(effects, "resistance").map(|e| e.amplifier);
            let health = st.session.health + st.session.health_display.absorption;
            let invulnerable = st.session.gamemode == crate::session::Gamemode::Creative;
            (health, resistance, st.session.hotbar_selected, invulnerable)
        };
        let armor: [ItemStack; 4] = {
            let inv = bot.component::<Inventory>().ok()?;
            let menu = &inv.inventory_menu;
            std::array::from_fn(|i| menu.slot(5 + i).cloned().unwrap_or(ItemStack::Empty))
        };
        let worn: [Worn; 4] = {
            let world = bot.world().ok()?;
            let w = world.read();
            const SLOTS: [Group; 4] = [Group::Head, Group::Chest, Group::Legs, Group::Feet];
            std::array::from_fn(|i| Worn::of(&armor[i], SLOTS[i], Some(&w.registries)))
        };
        let eye = bot.eye_position().ok()?;
        let bb = bot.component::<Physics>().ok()?.bounding_box;
        Some(Me {
            eye: [eye.x, eye.y, eye.z],
            body: Body::of(&bb),
            health,
            defense: Defense::of(&worn, resistance),
            selected,
            invulnerable,
        })
    }
}
