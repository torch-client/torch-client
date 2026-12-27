use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::entity::{LookDirection, Physics};
use azalea::physics::collision::sturdy::is_face_sturdy;
use azalea_core::direction::Direction;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::{BlockPos, Vec3};
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, EntityKind, ItemKind};
use azalea_world::World;

use super::auto_anchor::{REACH, WEIGHS, lands_on};
use super::auto_bow::solve::{Shot, solve};
use super::crystal_aura::{self, Body, Me, Rules, Scene, click_on};
use super::feedback::Feedback;
use super::hands::{self, Hold, Owner};
use super::hotbar::{Restore, held_or_first, stands};
use super::lead::{Path, forecast};
use super::outline::{Box3, Outline, block_box};
use super::place::{self, Fired, Want};
use super::registry::{Id, auto_cart as setting, options};
use super::sent::{
    Look, box_distance, centre, cos_toward, distance, outline_trace, ray_entry, sent_view,
    view_vector,
};
use super::turn::SilentTurn;
use super::{Edge, MS_PER_TICK, Phase, Store, delay_ticks, roll_range, store};
use crate::play::interaction::{
    has_ammo, is_using_item, module_light, module_use_item, module_use_on, use_ticks,
};
use crate::play::inventory_bridge::swap_with_hotbar;
use crate::play::placement::{has_use_interaction, replaceable};
use crate::session::{CameraAim, InteractionHand, SharedMutex};
use crate::util::combat::{
    self, TNT_MINECART_MAX_POWER, TNT_MINECART_MAX_SPEED, TNT_MINECART_POWER,
};
use crate::util::projectile::{self, ARROW, CROSSBOW_ARROW};

options! {
    pub enum CartWeapon {
        Auto = "Auto",
        Bow = "Bow",
        Crossbow = "Crossbow",
    }
}

const DRAW: i32 = projectile::MIN_DRAW + 1;
const FLIGHT: f64 = 7.0;
const SHOT_WAIT: i64 = 14;
const FIRE_GAP: f64 = 0.2;
const FLOOR_AIMS: [[f64; 2]; 5] = [[0.5, 0.5], [0.2, 0.5], [0.8, 0.5], [0.5, 0.2], [0.5, 0.8]];
const AIM_LOW: f64 = 0.15;
const AIM_SIDE: f64 = 0.3;
const FIRE_SLACK: i64 = 4;
const SPENT_TICKS: i64 = 40;
const LOAD_TICKS: i32 = 60;
const BLAST_REACH: f64 = 2.0 * TNT_MINECART_POWER as f64;
const RANGE_SLACK: f64 = 1.5;
const SWING_REACH: f64 = 4.0;
const SWING_GROW: f64 = 0.3;
const SELF_GAP: f64 = 1.0;
const PLAN_REACH: f64 = REACH - 0.2;
const NEAR_SHOT: f64 = 8.0;
const WAIT_TICKS: i64 = 20;
const ARRIVE_TICKS: i64 = 10;
const HOLD_TICKS: i64 = 60;
const QUIET_TICKS: i64 = 3;
const SEQUENCE_TICKS: i64 = 30;
const GRACE_TICKS: i64 = 3;
const REUSE: i32 = 3;
const REUSE_UP: i32 = 1;
const DRAW_GRACE: i64 = 10;
const SLOT_HOLD: i64 = 4;
const REFILL_WAIT: i64 = 30;
const UNSEEN: i32 = i32::MIN;
const RETRY_TICKS: i64 = 4;
const CART_LIFT: f64 = 0.0625;
const CART_HEIGHT: f64 = 0.7;
const CART_HALF: f64 = 0.49;
const FAR: f64 = 256.0;
const SHIELDS: [&str; 9] = [
    "obsidian",
    "crying_obsidian",
    "cobblestone",
    "cobbled_deepslate",
    "stone",
    "deepslate",
    "netherrack",
    "end_stone",
    "dirt",
];
const SHIELD_GAIN: f32 = 2.0;
const SHIELD_WEIGHS: usize = 6;
const WHY_TICKS: i64 = 20;
const SHIELD_TICKS: i64 = HOLD_TICKS;
const MOST_LEAD: i64 = 40;
const OWNER: &str = "auto_cart";
const BOX_ARGB: u32 = 0x2DFF_4040;

static EDGE: Edge = Edge::new(Id::AutoCart);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

static DRAWING: AtomicBool = AtomicBool::new(false);

static STILL: AtomicBool = AtomicBool::new(false);

struct Run {
    aim: Option<[f64; 3]>,
    spot: Option<Spot>,
    shown: Option<Box3>,
    silent: SilentTurn,
    turn: f32,
    next: i64,
    restore: Option<Restore>,
    sent: Option<(BlockPos, i64)>,
    quiet: Option<i64>,
    turn_ends: i64,
    choosing: bool,
    cart_slot: Option<u8>,
    next_refill: i64,
    still: Option<i64>,
    expect: Option<(BlockPos, i64)>,
    good: i64,
    acted: i64,
    drawing: bool,
    last_eye: Option<[f64; 3]>,
    shot: Option<(i32, i64)>,
    shielded: Option<i64>,
    lit: Option<(BlockPos, i64)>,
    wary: bool,
    spent: [Option<i64>; 9],
    next_load: i64,
    feedback: Feedback,
    next_why: i64,
    outline: Outline,
    published: bool,
}

impl Run {
    const IDLE: Run = Run {
        aim: None,
        spot: None,
        shown: None,
        silent: SilentTurn::IDLE,
        turn: 0.0,
        next: 0,
        restore: None,
        sent: None,
        quiet: None,
        turn_ends: 0,
        choosing: false,
        cart_slot: None,
        next_refill: 0,
        still: None,
        expect: None,
        good: 0,
        acted: 0,
        drawing: false,
        last_eye: None,
        shot: None,
        shielded: None,
        lit: None,
        wary: false,
        spent: [None; 9],
        next_load: 0,
        feedback: Feedback::NEW,
        next_why: 0,
        outline: Outline::new(OWNER, false),
        published: false,
    };

    fn idle(&mut self) {
        self.aim = None;
        self.spot = None;
        self.shown = None;
    }

    fn watch_fire(&mut self, bot: &Client, now: i64) {
        let Some((cell, until)) = self.lit else {
            return;
        };
        if bot.world().is_ok_and(|w| burns(&w.read(), cell)) {
            self.lit = None;
            self.wary = false;
        } else if now >= until {
            self.lit = None;
            self.wary = true;
        }
    }

    fn take_slot(&mut self, bot: &Client, selected: u8, slot: u8, now: i64) {
        let home = if self.restore.is_none() {
            super::auto_web::hand_over()
        } else {
            None
        };
        Restore::take(&mut self.restore, bot, home.unwrap_or(selected), slot, now);
    }

    fn face(&mut self, s: &Store, spot: Spot, shown: Box3, aim: Option<[f64; 3]>) {
        if self.spot != Some(spot) {
            self.turn = roll_range(s.range(setting::TURN));
            self.spot = Some(spot);
        }
        self.shown = Some(shown);
        if aim.is_some() {
            self.aim = aim;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Rail(BlockPos),
    Cart(i32),
    Shield(BlockPos),
    Fire(BlockPos),
}

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Hand,
    Idle,
    Busy,
    Draw,
    Release,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoCart)
}

pub(super) fn drawing() -> bool {
    DRAWING.load(Relaxed)
}

pub(super) fn standing() -> bool {
    enabled() && STILL.load(Relaxed)
}

fn imprisons() -> bool {
    store().flag(setting::IMPRISON) && super::auto_web::enabled()
}

pub fn drives_camera() -> bool {
    enabled()
        && (store().flag(setting::CAMERA) || (imprisons() && super::auto_web::drives_camera()))
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    if drives_camera() {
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
        store().flag(setting::MOVE_FIX),
    )
}

pub fn use_gate(bot: &Client, shared: &SharedMutex, held: bool, clicked: bool) -> (bool, bool) {
    let hand = (held, clicked);
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return hand,
        Phase::Stopped => {
            let mut run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            DRAWING.store(false, Relaxed);
            STILL.store(false, Relaxed);
            shared.lock().unwrap().session.auto_cart = None;
            Restore::end(run.restore, bot);
            run.outline.reset();
            return hand;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            DRAWING.store(false, Relaxed);
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    STILL.store(false, Relaxed);
    let button = act(bot, shared, s, run, now);
    if !STILL.load(Relaxed) {
        run.still = None;
    }
    match button {
        Button::Busy | Button::Draw => run.acted = now,
        Button::Release => run.acted = now - SLOT_HOLD,
        Button::Hand | Button::Idle => {}
    }
    run.drawing = button == Button::Draw;
    DRAWING.store(run.drawing, Relaxed);
    if matches!(button, Button::Hand | Button::Idle) {
        run.idle();
        run.turn_ends = run.turn_ends.min(now + GRACE_TICKS);
    }
    if button == Button::Idle && now - run.acted >= SLOT_HOLD {
        Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
    }
    run.outline
        .show(run.shown.filter(|_| s.flag(setting::RENDER)), BOX_ARGB);
    let placed = run.sent.is_some_and(|(_, at)| now - at < ARRIVE_TICKS);
    if run.choosing {
        if button == Button::Idle && now < run.turn_ends {
            hands::claim(Owner::Cart, now, Hold::Working, 0.0);
        }
    } else if placed || run.drawing || now < run.turn_ends {
        hands::commit(Owner::Cart, now);
    }

    let camera = run.aim.filter(|_| drives_camera());
    if camera.is_some() || run.published {
        run.published = camera.is_some();
        shared.lock().unwrap().session.auto_cart = camera.map(|aim| CameraAim {
            aim,
            turn: run.turn,
        });
    }

    match button {
        Button::Hand => hand,
        Button::Draw => (true, false),
        Button::Release => (false, false),
        Button::Idle | Button::Busy => {
            if run.restore.is_some() {
                (false, false)
            } else {
                hand
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Arm {
    slot: u8,
    crossbow: bool,
    flame: bool,
}

impl Arm {
    fn ticks(self, far: f64) -> f64 {
        if self.crossbow {
            (far / CROSSBOW_ARROW).ceil()
        } else {
            f64::from(draw_for(far)) + FLIGHT
        }
    }

    fn clicks(self) -> usize {
        if self.flame { 2 } else { 3 }
    }
}

#[derive(Default)]
struct Stock {
    rail: Option<u8>,
    cart: Option<u8>,
    flint: Option<u8>,
    flame: Option<u8>,
    plain: Option<u8>,
    loaded: Option<u8>,
    empty: Option<u8>,
    spent: bool,
    shield: Option<u8>,
}

impl Stock {
    fn read(shared: &SharedMutex, selected: u8, spent: &mut [Option<i64>; 9], now: i64) -> Stock {
        let st = shared.lock().unwrap();
        let bar = &st.session.hotbar;
        let item = |i: u8| bar.get(i as usize).map_or("", |x| x.item);
        let flame = |i: u8| {
            bar.get(i as usize)
                .is_some_and(|x| x.extra.enchantments.iter().any(|(n, _)| n == "flame"))
        };
        let charged = |i: u8| bar.get(i as usize).is_some_and(|x| x.charged);
        let rocket = |i: u8| bar.get(i as usize).is_some_and(|x| x.rocket);
        for (i, at) in (0u8..).zip(spent.iter_mut()) {
            if item(i) != "crossbow" || !charged(i) || at.is_some_and(|at| now - at >= SPENT_TICKS)
            {
                *at = None;
            }
        }
        let fired = |i: u8| spent.get(i as usize).is_some_and(|at| at.is_some());
        Stock {
            rail: held_or_first(selected, |i| item(i) == "rail"),
            cart: held_or_first(selected, |i| item(i) == "tnt_minecart"),
            flint: held_or_first(selected, |i| item(i) == "flint_and_steel"),
            flame: held_or_first(selected, |i| item(i) == "bow" && flame(i)),
            plain: held_or_first(selected, |i| item(i) == "bow" && !flame(i)),
            loaded: held_or_first(selected, |i| {
                item(i) == "crossbow" && charged(i) && !rocket(i) && !fired(i)
            }),
            empty: held_or_first(selected, |i| item(i) == "crossbow" && !charged(i)),
            spent: (0..9).any(fired),
            shield: SHIELDS
                .iter()
                .find_map(|&name| held_or_first(selected, |i| item(i) == name)),
        }
    }

    fn crossbow(&self) -> bool {
        self.loaded.is_some() || self.empty.is_some() || self.spent
    }

    fn arm(&self, choice: CartWeapon, arrows: bool, drawn: Option<u8>) -> Option<Arm> {
        let bow = |slot, flame| Arm {
            slot,
            crossbow: false,
            flame,
        };
        let flame = self.flame.map(|slot| bow(slot, true));
        let plain = self.plain.map(|slot| bow(slot, false));
        if drawn.is_some() {
            return [flame, plain]
                .into_iter()
                .flatten()
                .find(|arm| Some(arm.slot) == drawn);
        }
        let lights = self.flint.is_some();
        let flame = flame.filter(|_| arrows);
        let plain = plain.filter(|_| arrows && lights);
        let bolt = self.loaded.filter(|_| lights).map(|slot| Arm {
            slot,
            crossbow: true,
            flame: false,
        });
        match choice {
            CartWeapon::Bow => flame.or(plain),
            CartWeapon::Crossbow => bolt,
            CartWeapon::Auto => bolt.or(flame).or(plain.filter(|_| !self.crossbow())),
        }
    }
}

fn refill(bot: &Client, shared: &SharedMutex, last: Option<u8>) -> Option<(u16, u8)> {
    if shared.lock().unwrap().slot_screen {
        return None;
    }
    let inv = bot.component::<Inventory>().ok()?;
    if inv.carried.is_present() {
        return None;
    }
    let menu = &inv.inventory_menu;
    let cart = |i: usize| {
        menu.slot(i)
            .is_some_and(|x| x.is_present() && x.kind() == ItemKind::TntMinecart)
    };
    if menu.hotbar_slots_range().any(cart) {
        return None;
    }
    let source = menu
        .player_slots_without_hotbar_range()
        .find(|&i| cart(i))?;
    let first = *menu.hotbar_slots_range().start();
    let empty = |k: u8| {
        menu.slot(first + usize::from(k))
            .is_some_and(|x| x.is_empty())
    };
    let target = last
        .filter(|&k| empty(k))
        .or_else(|| (0..9).find(|&k| empty(k)))?;
    Some((source as u16, target))
}

struct Cart {
    id: i32,
    body: Body,
}

enum Plan {
    Idle,
    Shoot {
        cart: Cart,
        aim: Option<[f64; 3]>,
        lands: bool,
        shield: Option<Shield>,
    },
    Cart {
        cell: BlockPos,
        aim: [f64; 3],
        hit: Option<BlockHitResult>,
        shield: Option<Shield>,
    },
    Fire {
        cell: BlockPos,
        aim: [f64; 3],
        hit: Option<BlockHitResult>,
    },
    Rail {
        cell: BlockPos,
        aim: [f64; 3],
        ready: bool,
        shield: Option<Shield>,
    },
}

impl Plan {
    fn shield(&self) -> Option<Shield> {
        match self {
            Plan::Idle | Plan::Fire { .. } => None,
            Plan::Shoot { shield, .. } | Plan::Cart { shield, .. } | Plan::Rail { shield, .. } => {
                *shield
            }
        }
    }
}

#[derive(Clone, Copy)]
struct Shield {
    cell: BlockPos,
    aim: [f64; 3],
    ready: bool,
}

#[derive(Clone, Copy)]
struct Kindle {
    cell: BlockPos,
    aim: [f64; 3],
}

#[derive(Clone, Copy)]
struct Solved {
    draw: i32,
    look: Look,
    light: Option<Kindle>,
}

fn act(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) -> Button {
    let view = sent_view(bot);
    let motion = match (run.last_eye, view) {
        (Some(a), Some((b, _))) => [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
        _ => [0.0; 3],
    };
    run.last_eye = view.map(|(eye, _)| eye);
    run.watch_fire(bot, now);

    let drawn = use_ticks(ItemKind::Bow).filter(|_| run.drawing);
    let loading = use_ticks(ItemKind::Crossbow).filter(|_| run.drawing);
    if drawn.is_none() && loading.is_none() && (is_using_item() || super::eats(bot, shared)) {
        return Button::Hand;
    }
    let give_up = |run: &mut Run| {
        if drawn.is_some() || loading.is_some() {
            Restore::end(run.restore.take(), bot);
        }
        Button::Idle
    };
    let in_grace = |run: &Run| drawn.is_some() && now - run.good <= DRAW_GRACE;
    if super::freecam::active()
        || crate::play::riding::hands_busy()
        || bot.is_mining()
        || hands::taken(Owner::Cart, now, hands::ANY)
    {
        run.acted = now - SLOT_HOLD;
        return give_up(run);
    }
    let Some(me) = Me::read(bot, shared) else {
        return give_up(run);
    };
    let feedback = s.flag(setting::FEEDBACK);
    let held = bot.selected_hotbar_slot().unwrap_or(me.selected);
    if let Some(ticks) = loading {
        run.idle();
        let loaded = shared
            .lock()
            .unwrap()
            .session
            .hotbar
            .get(usize::from(held))
            .is_some_and(|x| x.charged);
        if loaded || ticks >= LOAD_TICKS {
            run.next_load = now + RETRY_TICKS;
            return Button::Release;
        }
        if feedback {
            run.feedback
                .status(shared, now, crate::lang::tr!("modmsg.auto_cart.reload"));
        }
        return Button::Draw;
    }
    let rules = Rules {
        power: TNT_MINECART_POWER,
        self_power: TNT_MINECART_MAX_POWER,
        target_range: s.num(setting::TARGET_RANGE) as f64,
        min_damage: s.num(setting::MIN_DAMAGE),
        max_self: s.num(setting::MAX_SELF),
        anti_suicide: s.flag(setting::ANTI_SUICIDE),
        face: None,
        difficulty: crystal_aura::difficulty(s.flag(setting::IGNORE_PEACEFUL)),
    };
    let reach = s.num(setting::SHOT_RANGE) as f64;
    let wide = Rules {
        target_range: rules.target_range.max(reach + BLAST_REACH),
        ..rules
    };
    let mut scene = Scene::gather(bot, &me, &wide, reach);
    let slack = if matches!(
        run.spot,
        Some(Spot::Rail(_) | Spot::Shield(_) | Spot::Fire(_))
    ) {
        RANGE_SLACK
    } else {
        0.0
    };
    let rail_range = rules.target_range + slack;
    let close = scene
        .feet()
        .any(|feet| distance(feet, me.body.feet) <= rail_range);
    let no_target = |run: &mut Run| {
        if feedback {
            let line = crate::lang::trf!("modmsg.blast.no_target", "AutoCart", rules.target_range);
            run.feedback.once(shared, now, line);
        }
        if in_grace(run) {
            return Button::Draw;
        }
        give_up(run)
    };
    if scene.targets.is_empty() {
        return no_target(run);
    }
    let speeds: Vec<(i32, [f64; 3])> = scene
        .bodies()
        .map(|(id, body, _)| (id, super::lead::track(id, body.feet).speed()))
        .collect();
    let shooting =
        drawn.is_some() || run.expect.is_some() || matches!(run.spot, Some(Spot::Cart(_)));
    if s.flag(setting::REFILL)
        && close
        && !shooting
        && now >= run.next_refill
        && let Some((source, target)) = refill(bot, shared, run.cart_slot)
    {
        let up = now - *run.still.get_or_insert(now);
        if stands(up, motion[0].hypot(motion[2])) {
            swap_with_hotbar(bot, source, target);
            run.next_refill = now + REFILL_WAIT;
        }
        STILL.store(true, Relaxed);
        run.next_why = run.next_why.max(now + RETRY_TICKS);
    }
    let stock = Stock::read(shared, held, &mut run.spent, now);
    let arrows = has_ammo(bot, false);
    let choice = s.choice(setting::WEAPON);
    let arm = stock.arm(choice, arrows, drawn.map(|_| held));
    let stocked = stock.rail.is_some() && stock.cart.is_some() && arm.is_some();

    let mut carts = Vec::new();
    super::nearby::each(bot, |e| {
        if e.kind == EntityKind::TntMinecart {
            carts.push(Cart {
                id: e.id,
                body: Body::of(&e.physics.bounding_box),
            });
        }
    });
    if let Some((cell, at)) = run.expect {
        let shown = carts
            .iter()
            .find(|c| distance(c.body.feet, on_rail(cell)) <= 1.0);
        if let Some(cart) = shown {
            if let Some((id, _)) = &mut run.shot
                && *id == UNSEEN
            {
                *id = cart.id;
            }
            run.expect = None;
        } else if now - at > ARRIVE_TICKS {
            run.expect = None;
        } else if arm.is_some() && run.shot.is_none_or(|(_, shot)| shot < at) {
            carts.push(cart_on(cell));
        }
    }
    let in_range = carts
        .iter()
        .any(|c| box_distance(me.eye, c.body.min, c.body.max) <= reach);
    if arm.is_none()
        && s.flag(setting::RELOAD)
        && choice != CartWeapon::Bow
        && arrows
        && stock.flint.is_some()
        && (in_range || (stock.rail.is_some() && stock.cart.is_some()))
        && scene
            .feet()
            .any(|feet| distance(feet, me.body.feet) <= reach)
    {
        if let Some(slot) = stock.empty.filter(|_| now >= run.next_load) {
            run.idle();
            run.choosing = false;
            if slot != me.selected {
                run.take_slot(bot, me.selected, slot, now);
            }
            if module_use_item(bot, shared, InteractionHand::Main)
                && use_ticks(ItemKind::Crossbow).is_some()
            {
                hands::acted(Owner::Cart);
                return Button::Draw;
            }
            run.next_load = now + RETRY_TICKS;
            return Button::Busy;
        }
        if stock.spent {
            run.idle();
            return Button::Busy;
        }
    }
    if !close && !in_range {
        return no_target(run);
    }
    let asking = feedback && now >= run.next_why;
    let Some(arm) = arm else {
        if asking && close {
            run.next_why = now + WHY_TICKS;
            run.feedback
                .status(shared, now, missing(&stock, arrows, choice));
        }
        return give_up(run);
    };
    let aimed = if arm.crossbow {
        view.and_then(|(eye, _)| {
            let look = bot.component::<LookDirection>().ok()?;
            Some((
                eye,
                Look {
                    yaw: look.y_rot(),
                    pitch: look.x_rot(),
                },
            ))
        })
    } else {
        view
    };
    let lit = run.lit.filter(|_| !run.wary).map(|(cell, _)| cell);
    let rails = stock.rail.filter(|_| stocked).and_then(|slot| {
        let inv = bot.component::<Inventory>().ok()?;
        inv.inventory_menu
            .slot(InteractionHand::Main.menu_slot(slot))
            .cloned()
    });
    let may_shield = s.flag(setting::SHIELD)
        && drawn.is_none()
        && run.shielded.is_none_or(|at| now - at >= SHIELD_TICKS);
    let shields = stock.shield.filter(|_| may_shield).and_then(|slot| {
        let inv = bot.component::<Inventory>().ok()?;
        inv.inventory_menu
            .slot(InteractionHand::Main.menu_slot(slot))
            .cloned()
    });
    let on_ground = bot.component::<Physics>().is_ok_and(|p| p.on_ground());
    let predict = s.flag(setting::PREDICT);
    let ping = if predict {
        super::auto_web::ping_ticks(bot)
    } else {
        0
    };
    let hold = run.sent.is_some_and(|(_, at)| {
        now - at < ARRIVE_TICKS
            || (now - at < HOLD_TICKS
                && carts.iter().any(|c| {
                    box_distance(me.eye, c.body.min, c.body.max) <= NEAR_SHOT.min(reach)
                        && scene.bound(&rules, c.body.feet) > 0.0
                }))
    });
    let mut why: Option<String> = None;
    let mut worth = 0.0;
    let plan = {
        let Ok(world) = bot.world() else {
            return give_up(run);
        };
        let w = world.read();
        let shield = shields.as_ref();
        let now_only: &[(f64, Scene)] = &[];
        let shot = Search {
            w: &w,
            scene: &scene,
            present: &scene,
            futures: now_only,
            me: &me,
            rules: &rules,
            arm,
            lit,
            view,
            aimed,
            motion,
            on_ground,
            drawn,
            reach,
            shield,
        }
        .shot(carts);
        match shot {
            Some(plan) => plan,
            None if drawn.is_some() => Plan::Idle,
            None if hold => {
                why = Some(crate::lang::tr!("modmsg.auto_cart.hold").to_string());
                Plan::Idle
            }
            None if !close => Plan::Idle,
            None => {
                scene.keep_within(me.body.feet, rail_range);
                let futures = if predict {
                    let rate = if run.turn > 0.0 {
                        run.turn
                    } else {
                        mean(s.range(setting::TURN))
                    };
                    let clicks = arm.clicks() as f32 * mean(s.range(setting::DELAY)) / MS_PER_TICK;
                    let lead = |feet: [f64; 3]| {
                        let off = view
                            .and_then(|(eye, look)| cos_toward(view_vector(look), eye, feet))
                            .map_or(0.0, |c| c.acos().to_degrees());
                        let turn = (off as f32 / (rate / 1000.0 * MS_PER_TICK)).ceil();
                        let ticks = ping
                            + (turn + clicks).round() as i64
                            + arm.ticks(distance(me.eye, feet)) as i64;
                        ticks.clamp(0, MOST_LEAD) as usize
                    };
                    ahead(&w, &scene, &speeds, lead)
                } else {
                    Vec::new()
                };
                let likeliest = futures.first().map_or(&scene, |(_, f)| f);
                let search = Search {
                    w: &w,
                    scene: likeliest,
                    present: &scene,
                    futures: &futures,
                    me: &me,
                    rules: &rules,
                    arm,
                    lit,
                    view,
                    aimed,
                    motion,
                    on_ground,
                    drawn,
                    reach,
                    shield,
                };
                let plan = rails
                    .as_ref()
                    .and_then(|stack| search.spot(stack, run.spot));
                if let Some(Plan::Rail { cell, .. }) = &plan {
                    let spot = on_rail(*cell);
                    let delay = s.range(setting::DELAY);
                    let ticks = arm.ticks(distance(me.eye, spot));
                    worth = hands::worth(
                        likeliest.bound(&rules, spot),
                        ticks as f32,
                        &[delay; 3][..arm.clicks()],
                    );
                }
                if plan.is_none() && stocked && asking && rained_on(&w, me.body.feet) {
                    why = Some(crate::lang::tr!("modmsg.auto_cart.rain").to_string());
                }
                plan.unwrap_or(Plan::Idle)
            }
        }
    };

    let plan = match plan {
        Plan::Fire { .. } | Plan::Cart { .. } | Plan::Rail { .. }
            if imprisons() && now >= run.turn_ends =>
        {
            let from = run.quiet.get_or_insert(now + QUIET_TICKS);
            if super::auto_web::working() {
                *from = now + QUIET_TICKS;
            }
            if now < *from {
                why = Some(crate::lang::tr!("modmsg.auto_cart.imprison").to_string());
                Plan::Idle
            } else {
                run.quiet = None;
                run.turn_ends = now + SEQUENCE_TICKS;
                plan
            }
        }
        Plan::Idle => {
            run.quiet = None;
            if hold {
                run.turn_ends = run.turn_ends.max(now + 1);
            }
            plan
        }
        Plan::Shoot { .. } => {
            run.turn_ends = now + 1;
            plan
        }
        _ => plan,
    };

    match plan {
        Plan::Idle => {}
        Plan::Rail { .. } => {
            run.choosing = true;
            hands::claim(Owner::Cart, now, Hold::Working, worth);
            if hands::taken(Owner::Cart, now, worth) {
                run.acted = now - SLOT_HOLD;
                return give_up(run);
            }
        }
        Plan::Fire { .. } | Plan::Cart { .. } | Plan::Shoot { .. } => {
            run.choosing = false;
            hands::commit(Owner::Cart, now);
        }
    }

    if let Some(shield) = plan.shield() {
        run.face(
            s,
            Spot::Shield(shield.cell),
            block_box(shield.cell),
            Some(shield.aim),
        );
        if feedback {
            run.feedback
                .status(shared, now, crate::lang::tr!("modmsg.auto_cart.shield"));
        }
        if let Some(slot) = stock.shield
            && shield.ready
            && now >= run.next
        {
            if slot != me.selected {
                run.take_slot(bot, me.selected, slot, now);
            }
            if place::fire(
                bot,
                shared,
                &Want {
                    cell: shield.cell,
                    state: None,
                },
                REACH,
            ) == Fired::Placed
            {
                hands::acted(Owner::Cart);
                run.shielded = Some(now);
                run.next = now + delay_ticks(s.range(setting::DELAY));
            }
        }
        return Button::Busy;
    }

    match plan {
        Plan::Idle => {
            if asking {
                run.next_why = now + WHY_TICKS;
                if close && !stocked && why.is_none() {
                    why = Some(missing(&stock, arrows, choice));
                }
                if let Some(line) = why {
                    run.feedback.status(shared, now, line);
                }
            }
            if in_range && in_grace(run) {
                return Button::Draw;
            }
            give_up(run)
        }
        Plan::Shoot {
            cart, aim, lands, ..
        } => {
            run.good = now;
            run.face(s, Spot::Cart(cart.id), (cart.body.min, cart.body.max), aim);
            if let Some(ticks) = drawn {
                if ticks < DRAW || !lands {
                    if feedback && !lands {
                        run.feedback.status(
                            shared,
                            now,
                            crate::lang::tr!("modmsg.auto_cart.aiming"),
                        );
                    }
                    return Button::Draw;
                }
                hands::acted(Owner::Cart);
                run.next = now + SHOT_WAIT;
                run.shot = Some((cart.id, now));
                run.shielded = None;
                if feedback {
                    run.feedback
                        .event(shared, now, crate::lang::tr!("modmsg.auto_cart.shot"));
                }
                return Button::Release;
            }
            if feedback {
                if run
                    .shot
                    .is_some_and(|(id, at)| id == cart.id && now - at >= SHOT_WAIT)
                {
                    run.shot = None;
                    run.feedback
                        .event(shared, now, crate::lang::tr!("modmsg.auto_cart.dud"));
                } else if run.shot.is_none() && !lands {
                    run.feedback
                        .status(shared, now, crate::lang::tr!("modmsg.auto_cart.aiming"));
                }
            }
            if !lands || now < run.next {
                return Button::Busy;
            }
            if arm.slot != me.selected {
                run.take_slot(bot, me.selected, arm.slot, now);
            }
            if arm.crossbow {
                if !module_use_item(bot, shared, InteractionHand::Main) {
                    run.next = now + RETRY_TICKS;
                    return Button::Busy;
                }
                hands::acted(Owner::Cart);
                let flight = arm.ticks(distance(me.eye, cart.body.feet)) as i64;
                run.next = now + flight + SHOT_WAIT - FLIGHT as i64;
                run.next_why = now + WHY_TICKS;
                run.shot = Some((cart.id, now));
                run.shielded = None;
                run.spent[usize::from(arm.slot)] = Some(now);
                if feedback {
                    run.feedback
                        .event(shared, now, crate::lang::tr!("modmsg.auto_cart.shot"));
                }
                return Button::Release;
            }
            if module_use_item(bot, shared, InteractionHand::Main)
                && use_ticks(ItemKind::Bow).is_some()
            {
                hands::acted(Owner::Cart);
                return Button::Draw;
            }
            run.next = now + RETRY_TICKS;
            Button::Busy
        }
        Plan::Fire { cell, aim, hit } => {
            run.face(s, Spot::Fire(cell), block_box(cell), Some(aim));
            let waiting = run.lit.is_some_and(|(lit, _)| lit == cell);
            if feedback {
                let line = if waiting {
                    crate::lang::tr!("modmsg.auto_cart.fire_wait")
                } else {
                    crate::lang::tr!("modmsg.auto_cart.fire")
                };
                run.feedback.status(shared, now, line);
            }
            if let (Some(slot), Some(hit)) = (stock.flint, hit)
                && !waiting
                && now >= run.next
            {
                if slot != me.selected {
                    run.take_slot(bot, me.selected, slot, now);
                }
                module_light(bot, shared, &hit);
                hands::acted(Owner::Cart);
                run.lit = Some((
                    cell,
                    now + ARRIVE_TICKS.max(super::auto_web::ping_ticks(bot) + FIRE_SLACK),
                ));
                if imprisons() {
                    run.turn_ends = now + SEQUENCE_TICKS;
                }
                run.next = now + delay_ticks(s.range(setting::DELAY));
            }
            Button::Busy
        }
        Plan::Cart { cell, aim, hit, .. } => {
            run.face(s, Spot::Rail(cell), block_box(cell), Some(aim));
            let waiting = run
                .sent
                .is_some_and(|(rail, at)| rail == cell && now - at < WAIT_TICKS);
            if feedback {
                let line = if waiting {
                    crate::lang::tr!("modmsg.auto_cart.waiting")
                } else if hit.is_none() {
                    crate::lang::tr!("modmsg.auto_cart.turning")
                } else {
                    crate::lang::tr!("modmsg.auto_cart.cart")
                };
                run.feedback.status(shared, now, line);
            }
            if let (Some(slot), Some(hit)) = (stock.cart, hit)
                && !waiting
                && now >= run.next
            {
                if slot != me.selected {
                    run.take_slot(bot, me.selected, slot, now);
                }
                module_use_on(bot, shared, &hit, InteractionHand::Main);
                hands::acted(Owner::Cart);
                run.sent = Some((cell, now));
                run.expect = Some((cell, now));
                run.cart_slot = Some(slot);
                if imprisons() {
                    run.turn_ends = now + SEQUENCE_TICKS;
                }
                run.next = now + delay_ticks(s.range(setting::DELAY));
            }
            Button::Busy
        }
        Plan::Rail {
            cell, aim, ready, ..
        } => {
            run.face(s, Spot::Rail(cell), block_box(cell), Some(aim));
            if feedback {
                run.feedback
                    .status(shared, now, crate::lang::tr!("modmsg.auto_cart.rail"));
            }
            if let Some(slot) = stock.rail
                && ready
                && now >= run.next
            {
                if slot != me.selected {
                    run.take_slot(bot, me.selected, slot, now);
                }
                if place::fire(bot, shared, &Want { cell, state: None }, REACH) == Fired::Placed {
                    hands::acted(Owner::Cart);
                    run.choosing = false;
                    if imprisons() {
                        run.turn_ends = now + SEQUENCE_TICKS;
                    }
                    run.next = now + delay_ticks(s.range(setting::DELAY));
                }
            }
            Button::Busy
        }
    }
}

struct Search<'a> {
    w: &'a World,
    scene: &'a Scene,
    present: &'a Scene,
    futures: &'a [(f64, Scene)],
    me: &'a Me,
    rules: &'a Rules,
    arm: Arm,
    lit: Option<BlockPos>,
    view: Option<([f64; 3], Look)>,
    aimed: Option<([f64; 3], Look)>,
    motion: [f64; 3],
    on_ground: bool,
    drawn: Option<i32>,
    reach: f64,
    shield: Option<&'a ItemStack>,
}

impl Search<'_> {
    fn shot(&self, carts: Vec<Cart>) -> Option<Plan> {
        let mut best: Option<(f32, Cart, Option<Solved>, Option<Shield>)> = None;
        for cart in carts {
            if box_distance(self.me.eye, cart.body.min, cart.body.max) > self.reach
                || gap(&self.me.body, &cart.body) < SELF_GAP
                || self.wet(&cart)
            {
                continue;
            }
            let target = centre(cart.body.min, cart.body.max);
            let solved = self
                .solve(&cart)
                .filter(|s| s.light.is_none() || self.drawn.is_none());
            if solved.is_none() && self.drawn.is_none() {
                continue;
            }
            let rules = self.powered(
                solved.map(|s| s.draw).or(self.drawn).unwrap_or(DRAW),
                target,
            );
            let beat = best.as_ref().map_or(0.0, |b| b.0);
            let arrow = solved.map(|s| (s.draw, s.look));
            if let Some((d, shield)) =
                self.guarded(&rules, cart.body.feet, &cart, arrow, None, beat)
            {
                best = Some((d, cart, solved, shield));
            }
        }
        let (_, cart, solved, shield) = best?;
        if let Some(light) = solved.and_then(|s| s.light) {
            return Some(self.fire(light));
        }
        let aim = solved.map(|s| {
            let dir = view_vector(s.look);
            std::array::from_fn(|i| self.me.eye[i] + dir[i] * FAR)
        });
        let draw = self.drawn.or(solved.map(|s| s.draw)).unwrap_or(DRAW);
        let ripe = self
            .drawn
            .is_none_or(|ticks| ticks >= self.least_draw(&cart));
        let lands = ripe
            && self
                .aimed
                .is_some_and(|(eye, look)| self.strikes(&self.arrow(eye, draw), look, &cart));
        Some(Plan::Shoot {
            cart,
            aim,
            lands,
            shield,
        })
    }

    fn fire(&self, light: Kindle) -> Plan {
        let hit = self
            .view
            .and_then(|(eye, look)| click_on(self.w, eye, look, light.cell.down(1), REACH))
            .filter(|hit| hit.direction == Direction::Up);
        Plan::Fire {
            cell: light.cell,
            aim: light.aim,
            hit,
        }
    }

    fn guarded(
        &self,
        rules: &Rules,
        center: [f64; 3],
        cart: &Cart,
        arrow: Option<(i32, Look)>,
        click: Option<[f64; 3]>,
        beat: f32,
    ) -> Option<(f32, Option<Shield>)> {
        let plain = self.scene.weigh(self.w, self.me, rules, center, None, beat);
        if let Some(shield) = self.shield_for(rules, center, cart, arrow, click)
            && let Some(d) =
                self.scene
                    .weigh_shielded(self.w, self.me, rules, center, shield.cell, beat)
        {
            return Some((d, Some(shield)));
        }
        plain.map(|d| (d, None))
    }

    fn worth(&self, rules: &Rules, center: [f64; 3]) -> bool {
        let rules = if self.shield.is_some() {
            Rules {
                max_self: f32::INFINITY,
                anti_suicide: false,
                ..*rules
            }
        } else {
            *rules
        };
        self.scene
            .weigh(self.w, self.me, &rules, center, None, 0.0)
            .is_some()
    }

    fn shield_for(
        &self,
        rules: &Rules,
        center: [f64; 3],
        cart: &Cart,
        arrow: Option<(i32, Look)>,
        click: Option<[f64; 3]>,
    ) -> Option<Shield> {
        let stack = self.shield?;
        let body = &self.me.body;
        let to = Vec3::new(center[0], center[1], center[2]);
        let (mut rays, mut count) = (Vec::new(), 0u32);
        combat::seen_points(body.min, body.max, |from| {
            count += 1;
            if combat::clear(&self.w.chunks, from, to) {
                rays.push(from);
            }
        });
        if rays.is_empty() {
            return None;
        }
        let before = self
            .me
            .blast(rules, center, rays.len() as f32 / count as f32);
        let home = BlockPos::new(
            center[0].floor() as i32,
            center[1].floor() as i32,
            center[2].floor() as i32,
        );
        let around = PLAN_REACH.ceil() as i32 + 1;
        let at = self.me.eye.map(|v| v.floor() as i32);
        let mut crossed: Vec<(BlockPos, u32)> = Vec::new();
        for &from in &rays {
            let (a, b) = ([from.x, from.y, from.z], [to.x, to.y, to.z]);
            let lo: [i32; 3] =
                std::array::from_fn(|i| (a[i].min(b[i]).floor() as i32).max(at[i] - around));
            let hi: [i32; 3] =
                std::array::from_fn(|i| (a[i].max(b[i]).floor() as i32).min(at[i] + around));
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        let cell = BlockPos::new(x, y, z);
                        if cell == home || !combat::crosses_cell(from, to, cell) {
                            continue;
                        }
                        match crossed.iter_mut().find(|c| c.0 == cell) {
                            Some(c) => c.1 += 1,
                            None => crossed.push((cell, 1)),
                        }
                    }
                }
            }
        }
        crossed.sort_by(|a, b| b.1.cmp(&a.1));
        let eye = Vec3::new(self.me.eye[0], self.me.eye[1], self.me.eye[2]);
        let mut best: Option<(f32, Shield)> = None;
        let mut weighed = 0;
        for (cell, _) in crossed {
            if weighed == SHIELD_WEIGHS {
                break;
            }
            let empty = self
                .w
                .get_block_state(cell)
                .and_then(|st| replaceable(st, BlockKind::Obsidian))
                == Some(true);
            if !empty
                || self.scene.occupied(self.me, cell)
                || click
                    .is_some_and(|p| combat::crosses_cell(eye, Vec3::new(p[0], p[1], p[2]), cell))
                || arrow.is_some_and(|(draw, look)| {
                    !self.meets(&self.arrow(self.me.eye, draw), look, cart, Some(cell))
                })
            {
                continue;
            }
            let clicks = place::candidates(
                self.w,
                self.me.eye,
                PLAN_REACH,
                stack,
                &Want { cell, state: None },
                true,
            );
            let Some(first) = clicks.first() else {
                continue;
            };
            weighed += 1;
            let seen = combat::seen_percent_with(&self.w.chunks, center, body.min, body.max, cell);
            let after = self.me.blast(rules, center, seen);
            if best.as_ref().is_none_or(|b| after < b.0) {
                let at = first.hit.location;
                let ready = lands_on(self.w, self.view, &clicks);
                best = Some((
                    after,
                    Shield {
                        cell,
                        aim: [at.x, at.y, at.z],
                        ready,
                    },
                ));
            }
        }
        best.filter(|(after, _)| before - after >= SHIELD_GAIN)
            .map(|(_, shield)| shield)
    }

    fn least_draw(&self, cart: &Cart) -> i32 {
        draw_for(distance(self.me.eye, centre(cart.body.min, cart.body.max)))
    }

    fn expected(&self, center: [f64; 3]) -> f32 {
        if self.futures.is_empty() {
            return self.scene.bound(self.rules, center);
        }
        self.futures
            .iter()
            .map(|(weight, scene)| *weight as f32 * scene.bound(self.rules, center))
            .sum()
    }

    fn solve(&self, cart: &Cart) -> Option<Solved> {
        let middle = centre(cart.body.min, cart.body.max);
        if self.arm.flame {
            return self.solve_at(cart, middle).map(|(draw, look)| Solved {
                draw,
                look,
                light: None,
            });
        }
        let (dx, dz) = (middle[0] - self.me.eye[0], middle[2] - self.me.eye[2]);
        let across = dx.hypot(dz).max(1e-6);
        let side = |by: f64| {
            [
                middle[0] - dz / across * by,
                middle[1],
                middle[2] + dx / across * by,
            ]
        };
        let low = [middle[0], cart.body.min[1] + AIM_LOW, middle[2]];
        let mut unlit: Option<Solved> = None;
        for target in [middle, low, side(AIM_SIDE), side(-AIM_SIDE)] {
            let Some((draw, look)) = self.solve_at(cart, target) else {
                continue;
            };
            let crossed = self.crossed(&self.arrow(self.me.eye, draw), look, cart);
            if crossed.iter().any(|&cell| self.burning(cell)) {
                return Some(Solved {
                    draw,
                    look,
                    light: None,
                });
            }
            if unlit.is_none()
                && let Some(light) = self.light(&crossed, cart)
            {
                unlit = Some(Solved {
                    draw,
                    look,
                    light: Some(light),
                });
            }
        }
        unlit
    }

    fn solve_at(&self, cart: &Cart, target: [f64; 3]) -> Option<(i32, Look)> {
        let draws = if self.arm.crossbow {
            0..=0
        } else {
            let least = self.least_draw(cart);
            let from = self.drawn.map_or(least, |ticks| (ticks + 1).max(least));
            from..=from.max(projectile::MAX_DRAW)
        };
        draws.into_iter().find_map(|draw| {
            let arrow = self.arrow(self.me.eye, draw);
            let look = solve(&arrow, target)?;
            self.meets(&arrow, look, cart, None).then_some((draw, look))
        })
    }

    fn strikes(&self, shot: &Shot, look: Look, cart: &Cart) -> bool {
        self.meets(shot, look, cart, None)
            && (self.arm.flame
                || self
                    .crossed(shot, look, cart)
                    .into_iter()
                    .any(|cell| self.burning(cell)))
    }

    fn crossed(&self, shot: &Shot, look: Look, cart: &Cart) -> Vec<BlockPos> {
        let mut cells: Vec<BlockPos> = Vec::new();
        for (k, a, b) in shot.flight.segments(shot.origin, shot.launch(look)) {
            let len = distance(a, b);
            if len < 1e-9 || distance(shot.origin, a) > self.reach.max(NEAR_SHOT) * 2.0 {
                break;
            }
            let grow = projectile::margin(k);
            let dir: [f64; 3] = std::array::from_fn(|i| (b[i] - a[i]) / len);
            let hit = ray_entry(
                a,
                dir,
                len,
                cart.body.min.map(|v| v - grow),
                cart.body.max.map(|v| v + grow),
            );
            let end: [f64; 3] = hit.map_or(b, |h| std::array::from_fn(|i| a[i] + dir[i] * h));
            let lo: [i32; 3] = std::array::from_fn(|i| a[i].min(end[i]).floor() as i32);
            let hi: [i32; 3] = std::array::from_fn(|i| a[i].max(end[i]).floor() as i32);
            let (from, to) = (
                Vec3::new(a[0], a[1], a[2]),
                Vec3::new(end[0], end[1], end[2]),
            );
            let mut step: Vec<(f64, BlockPos)> = Vec::new();
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        let cell = BlockPos::new(x, y, z);
                        if combat::crosses_cell(from, to, cell) {
                            let (min, max) = block_box(cell);
                            let mid = centre(min, max);
                            step.push(((0..3).map(|i| (mid[i] - a[i]) * dir[i]).sum(), cell));
                        }
                    }
                }
            }
            step.sort_by(|p, q| p.0.total_cmp(&q.0));
            for (_, cell) in step {
                if !cells.contains(&cell) {
                    cells.push(cell);
                }
            }
            if hit.is_some() {
                break;
            }
        }
        cells
    }

    fn burning(&self, cell: BlockPos) -> bool {
        self.lit == Some(cell) || burns(self.w, cell)
    }

    fn light(&self, crossed: &[BlockPos], cart: &Cart) -> Option<Kindle> {
        crossed.iter().rev().find_map(|&cell| {
            if !self.w.get_block_state(cell)?.is_air() {
                return None;
            }
            let base = cell.down(1);
            let floor = self.w.get_block_state(base)?;
            let kind = BlockKind::from(floor);
            let holds = is_face_sturdy(floor, Direction::Up) || kind == BlockKind::SoulSand;
            if !holds || kind == BlockKind::Tnt || has_use_interaction(floor) {
                return None;
            }
            let (min, max) = block_box(cell);
            let body = Body {
                feet: min,
                min,
                max,
            };
            if gap(&body, &cart.body) <= 0.0 || gap(&body, &self.me.body) < FIRE_GAP {
                return None;
            }
            let aim = FLOOR_AIMS
                .into_iter()
                .map(|[x, z]| [min[0] + x, min[1], min[2] + z])
                .find(|&aim| {
                    let past =
                        std::array::from_fn(|i| self.me.eye[i] + (aim[i] - self.me.eye[i]) * 1.2);
                    let seen = outline_trace(self.w, self.me.eye, past);
                    !seen.miss
                        && seen.block_pos == base
                        && seen.direction == Direction::Up
                        && distance(self.me.eye, aim) <= PLAN_REACH
                })?;
            Some(Kindle { cell, aim })
        })
    }

    fn wet(&self, cart: &Cart) -> bool {
        rained_on(self.w, cart.body.feet) || (self.arm.flame && rained_on(self.w, self.me.eye))
    }

    fn powered(&self, draw: i32, target: [f64; 3]) -> Rules {
        let arrow = self.arrow(self.me.eye, draw);
        let m = arrow.shooter;
        let speed = arrow.speed + (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
        let drop = (self.me.eye[1] - target[1]).max(0.0);
        let speed = (speed * speed + 0.1 * drop).sqrt();
        let most = TNT_MINECART_POWER + 1.5 * (speed as f32).min(TNT_MINECART_MAX_SPEED);
        Rules {
            self_power: most,
            ..*self.rules
        }
    }

    fn cells(&self) -> Vec<(bool, BlockPos)> {
        let mut cells: Vec<(bool, BlockPos)> = Vec::new();
        let feet: Vec<[f64; 3]> = if self.futures.is_empty() {
            self.scene.feet().collect()
        } else {
            self.futures
                .iter()
                .flat_map(|(_, scene)| scene.feet())
                .collect()
        };
        for feet in feet {
            let at = feet.map(|v| v.floor() as i32);
            let around = (-REUSE_UP..=REUSE_UP).flat_map(|dy| {
                (-REUSE..=REUSE).flat_map(move |dx| (-REUSE..=REUSE).map(move |dz| [dx, dy, dz]))
            });
            for [dx, dy, dz] in around {
                let beside = dy == 0 && dx.abs() <= 1 && dz.abs() <= 1;
                let cell = BlockPos::new(at[0] + dx, at[1] + dy, at[2] + dz);
                if cells.iter().any(|c| c.1 == cell) {
                    continue;
                }
                let Some(state) = self.w.get_block_state(cell) else {
                    continue;
                };
                let railed = matches!(
                    BlockKind::from(state),
                    BlockKind::Rail
                        | BlockKind::PoweredRail
                        | BlockKind::DetectorRail
                        | BlockKind::ActivatorRail
                );
                if railed || (beside && replaceable(state, BlockKind::Rail) == Some(true)) {
                    cells.push((railed, cell));
                }
            }
        }
        cells
    }

    fn arrow(&self, eye: [f64; 3], draw: i32) -> Shot {
        let (speed, shooter) = if self.arm.crossbow {
            (CROSSBOW_ARROW, [0.0; 3])
        } else {
            (projectile::bow_speed(draw), self.motion)
        };
        Shot {
            flight: ARROW,
            origin: ARROW.origin(eye),
            speed,
            shooter,
            on_ground: self.on_ground,
        }
    }

    fn meets(&self, shot: &Shot, look: Look, cart: &Cart, extra: Option<BlockPos>) -> bool {
        let (min, max) = (cart.body.min, cart.body.max);
        for (k, a, b) in shot.flight.segments(shot.origin, shot.launch(look)) {
            let len = distance(a, b);
            if len < 1e-9
                || distance(shot.origin, a) > self.reach.max(NEAR_SHOT) * 2.0
                || a[1] < min[1] - NEAR_SHOT
            {
                return false;
            }
            let grow = projectile::margin(k);
            let dir: [f64; 3] = std::array::from_fn(|i| (b[i] - a[i]) / len);
            let hit = ray_entry(a, dir, len, min.map(|v| v - grow), max.map(|v| v + grow));
            let to = hit.unwrap_or(len);
            let walled = extra.is_some_and(|cell| {
                let (lo, hi) = block_box(cell);
                ray_entry(a, dir, to, lo, hi).is_some()
            });
            if walled
                || self
                    .scene
                    .first_entity(a, dir, to, grow, Some(cart.id))
                    .is_some()
                || !self.open(a, dir, to)
            {
                return false;
            }
            if hit.is_some() {
                return true;
            }
        }
        false
    }

    fn open(&self, from: [f64; 3], dir: [f64; 3], len: f64) -> bool {
        combat::clear(
            &self.w.chunks,
            Vec3::new(from[0], from[1], from[2]),
            Vec3::new(
                from[0] + dir[0] * len,
                from[1] + dir[1] * len,
                from[2] + dir[2] * len,
            ),
        )
    }

    fn in_swing(&self, cart: &Cart) -> bool {
        let to = centre(self.me.body.min, self.me.body.max);
        let (lo, hi) = (
            cart.body.min.map(|v| v - SWING_GROW),
            cart.body.max.map(|v| v + SWING_GROW),
        );
        self.present.bodies().any(|(_, body, _)| {
            let eye = [
                body.feet[0],
                body.feet[1] + (body.max[1] - body.min[1]) * 0.9,
                body.feet[2],
            ];
            let len = distance(eye, to);
            if len > SWING_REACH || len < 1e-6 {
                return false;
            }
            let dir = std::array::from_fn(|i| (to[i] - eye[i]) / len);
            ray_entry(eye, dir, len, lo, hi).is_some()
        })
    }

    fn spot(&self, rails: &ItemStack, last: Option<Spot>) -> Option<Plan> {
        let mut cells: Vec<(bool, bool, f32, BlockPos)> = self
            .cells()
            .into_iter()
            .map(|(railed, cell)| {
                (
                    railed,
                    last == Some(Spot::Rail(cell)),
                    self.expected(on_rail(cell)),
                    cell,
                )
            })
            .filter(|c| c.2 > 0.0)
            .collect();
        cells.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)).then(b.2.total_cmp(&a.2)));
        cells
            .into_iter()
            .take(WEIGHS)
            .find_map(|(railed, _, _, cell)| {
                let cart = cart_on(cell);
                if self.in_swing(&cart)
                    || gap(&self.me.body, &cart.body) < SELF_GAP
                    || self.wet(&cart)
                {
                    return None;
                }
                let solved = self.solve(&cart)?;
                let arrow = Some((solved.draw, solved.look));
                let rules = self.powered(solved.draw, centre(cart.body.min, cart.body.max));
                let center = on_rail(cell);
                if !self.worth(&rules, center) {
                    return None;
                }
                if railed {
                    let aim = on_rail(cell);
                    let past =
                        std::array::from_fn(|i| self.me.eye[i] + (aim[i] - self.me.eye[i]) * 1.2);
                    let seen = outline_trace(self.w, self.me.eye, past);
                    let at = [seen.location.x, seen.location.y, seen.location.z];
                    if seen.miss || seen.block_pos != cell || distance(self.me.eye, at) > PLAN_REACH
                    {
                        return None;
                    }
                    let (_, shield) = self.guarded(&rules, center, &cart, arrow, Some(aim), 0.0)?;
                    if let Some(light) = solved.light {
                        return Some(self.fire(light));
                    }
                    let hit = self
                        .view
                        .and_then(|(eye, look)| click_on(self.w, eye, look, cell, REACH));
                    return Some(Plan::Cart {
                        cell,
                        aim,
                        hit,
                        shield,
                    });
                }
                let clicks = place::candidates(
                    self.w,
                    self.me.eye,
                    PLAN_REACH,
                    rails,
                    &Want { cell, state: None },
                    true,
                );
                let at = clicks.first()?.hit.location;
                let aim = [at.x, at.y, at.z];
                let (_, shield) = self.guarded(&rules, center, &cart, arrow, Some(aim), 0.0)?;
                Some(Plan::Rail {
                    cell,
                    aim,
                    ready: lands_on(self.w, self.view, &clicks),
                    shield,
                })
            })
    }
}

fn burns(w: &World, cell: BlockPos) -> bool {
    w.get_block_state(cell)
        .is_some_and(|s| matches!(BlockKind::from(s), BlockKind::Fire | BlockKind::SoulFire))
}

fn rained_on(w: &World, at: [f64; 3]) -> bool {
    crate::renderer::weather::raining_at(w, &[at.map(|v| v.floor() as i32)])
}

fn gap(a: &Body, b: &Body) -> f64 {
    let d: [f64; 3] =
        std::array::from_fn(|i| (a.min[i] - b.max[i]).max(b.min[i] - a.max[i]).max(0.0));
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn draw_for(far: f64) -> i32 {
    (DRAW..projectile::MAX_DRAW)
        .find(|&draw| projectile::bow_speed(draw) * FLIGHT >= far)
        .unwrap_or(projectile::MAX_DRAW)
}

fn mean((lo, hi): (f32, f32)) -> f32 {
    (lo + hi) * 0.5
}

fn ahead(
    w: &World,
    scene: &Scene,
    speeds: &[(i32, [f64; 3])],
    lead: impl Fn([f64; 3]) -> usize,
) -> Vec<(f64, Scene)> {
    let walked: Vec<(i32, Vec<Path>, usize)> = scene
        .bodies()
        .map(|(id, body, on_ground)| {
            let speed = speeds.iter().find(|s| s.0 == id).map_or([0.0; 3], |s| s.1);
            let ticks = lead(body.feet);
            (
                id,
                forecast(w, (body.min, body.max), speed, on_ground, ticks),
                ticks,
            )
        })
        .collect();
    let guesses = walked
        .iter()
        .map(|(_, paths, _)| paths.len())
        .max()
        .unwrap_or(0);
    (0..guesses)
        .map(|k| {
            let weight = walked
                .iter()
                .find(|(_, paths, _)| paths.len() > 1)
                .map_or(1.0, |(_, paths, _)| paths[k].weight);
            let moved = scene.moved(|id, body| {
                let Some((_, paths, ticks)) = walked.iter().find(|(i, _, _)| *i == id) else {
                    return *body;
                };
                let (min, max) = paths.get(k).unwrap_or(&paths[0]).boxes[*ticks];
                Body {
                    feet: [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5],
                    min,
                    max,
                }
            });
            (weight, moved)
        })
        .collect()
}

fn on_rail(cell: BlockPos) -> [f64; 3] {
    [
        f64::from(cell.x) + 0.5,
        f64::from(cell.y) + CART_LIFT,
        f64::from(cell.z) + 0.5,
    ]
}

fn cart_on(cell: BlockPos) -> Cart {
    let feet = on_rail(cell);
    let body = Body {
        min: [feet[0] - CART_HALF, feet[1], feet[2] - CART_HALF],
        max: [
            feet[0] + CART_HALF,
            feet[1] + CART_HEIGHT,
            feet[2] + CART_HALF,
        ],
        feet,
    };
    Cart { id: UNSEEN, body }
}

fn missing(stock: &Stock, arrows: bool, choice: CartWeapon) -> String {
    let mut missing = Vec::new();
    if stock.rail.is_none() {
        missing.push("rail");
    }
    if stock.cart.is_none() {
        missing.push("tnt_minecart");
    }
    let crossbow = match choice {
        CartWeapon::Auto => stock.crossbow() && stock.flame.is_none(),
        CartWeapon::Bow => false,
        CartWeapon::Crossbow => true,
    };
    if crossbow {
        if stock.loaded.is_none() {
            missing.push(if stock.crossbow() {
                "crossbow (loaded)"
            } else {
                "crossbow"
            });
        }
        if stock.flint.is_none() {
            missing.push("flint_and_steel");
        }
    } else if stock.plain.is_some() && stock.flame.is_none() {
        if stock.flint.is_none() {
            missing.push("flint_and_steel");
        }
    } else if stock.flame.is_none() {
        missing.push("bow");
    }
    if !arrows && !(crossbow && stock.loaded.is_some()) {
        missing.push("arrow");
    }
    crate::lang::trf!("modmsg.auto_cart.missing", missing.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bow(slot: u8, flame: bool) -> Option<Arm> {
        Some(Arm {
            slot,
            crossbow: false,
            flame,
        })
    }

    const BOLT: Option<Arm> = Some(Arm {
        slot: 3,
        crossbow: true,
        flame: false,
    });

    #[test]
    fn auto_takes_the_loaded_crossbow_then_the_flame_bow() {
        let all = Stock {
            flint: Some(0),
            flame: Some(1),
            plain: Some(2),
            loaded: Some(3),
            ..Stock::default()
        };
        assert_eq!(all.arm(CartWeapon::Auto, true, None), BOLT);
        assert_eq!(
            all.arm(CartWeapon::Auto, false, None),
            BOLT,
            "the arrow is in it"
        );
        assert_eq!(all.arm(CartWeapon::Bow, true, None), bow(1, true));
        let no_flint = Stock { flint: None, ..all };
        assert_eq!(no_flint.arm(CartWeapon::Auto, true, None), bow(1, true));
        assert_eq!(no_flint.arm(CartWeapon::Crossbow, true, None), None);
    }

    #[test]
    fn a_plain_bow_waits_for_flint_and_for_the_crossbow() {
        let plain = Stock {
            flint: Some(0),
            plain: Some(2),
            ..Stock::default()
        };
        assert_eq!(plain.arm(CartWeapon::Auto, true, None), bow(2, false));
        let empty = Stock {
            empty: Some(3),
            ..plain
        };
        assert_eq!(empty.arm(CartWeapon::Auto, true, None), None);
        assert_eq!(empty.arm(CartWeapon::Bow, true, None), bow(2, false));
    }

    #[test]
    fn a_draw_keeps_its_bow() {
        let all = Stock {
            flint: Some(0),
            flame: Some(1),
            plain: Some(2),
            loaded: Some(3),
            ..Stock::default()
        };
        assert_eq!(all.arm(CartWeapon::Auto, true, Some(2)), bow(2, false));
    }
}
