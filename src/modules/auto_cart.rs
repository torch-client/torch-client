use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::Physics;
use azalea::entity::inventory::Inventory;
use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::{BlockPos, Vec3};
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, EntityKind, ItemKind};
use azalea_world::World;

use super::auto_anchor::{REACH, WEIGHS, lands_on};
use super::auto_bow::solve::{Shot, solve};
use super::crystal_aura::{self, Body, Me, Rules, Scene, click_on};
use super::feedback::Feedback;
use super::hotbar::{Restore, held_or_first, stands};
use super::outline::{Box3, Outline, block_box};
use super::place::{self, Fired, Want};
use super::registry::{Id, auto_cart as setting};
use super::sent::{
    Look, box_distance, centre, distance, outline_trace, ray_entry, sent_view, view_vector,
};
use super::turn::SilentTurn;
use super::{Edge, Phase, Store, delay_ticks, roll, store};
use crate::play::interaction::{
    has_ammo, is_using_item, module_use_item, module_use_on, use_ticks,
};
use crate::play::inventory_bridge::swap_with_hotbar;
use crate::play::placement::replaceable;
use crate::session::{CameraAim, InteractionHand, SharedMutex};
use crate::util::combat::{TNT_MINECART_MAX_POWER, TNT_MINECART_POWER};
use crate::util::projectile::{self, ARROW};

const DRAW: i32 = projectile::MIN_DRAW + 1;
const FLIGHT: f64 = 7.0;
const SHOT_WAIT: i64 = 14;
const BLAST_REACH: f64 = 2.0 * TNT_MINECART_POWER as f64;
const RANGE_SLACK: f64 = 1.5;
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
const OWNER: &str = "auto_cart";
const BOX_ARGB: u32 = 0x2DFF_4040;

static EDGE: Edge = Edge::new(Id::AutoCart);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

static DRAWING: AtomicBool = AtomicBool::new(false);

static COMMITTED: AtomicBool = AtomicBool::new(false);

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
    cart_slot: Option<u8>,
    next_refill: i64,
    still: Option<i64>,
    expect: Option<(BlockPos, i64)>,
    good: i64,
    acted: i64,
    drawing: bool,
    last_eye: Option<[f64; 3]>,
    shot: Option<(i32, i64)>,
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
        cart_slot: None,
        next_refill: 0,
        still: None,
        expect: None,
        good: 0,
        acted: 0,
        drawing: false,
        last_eye: None,
        shot: None,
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
            let (lo, hi) = s.range(setting::TURN);
            self.turn = roll(lo, hi);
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

pub(super) fn committed() -> bool {
    enabled() && COMMITTED.load(Relaxed)
}

pub(super) fn standing() -> bool {
    enabled() && STILL.load(Relaxed)
}

fn imprisons() -> bool {
    store().flag(setting::IMPRISON) && super::auto_web::enabled()
}

pub fn drives_camera() -> bool {
    enabled() && imprisons() && super::auto_web::drives_camera()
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
            COMMITTED.store(false, Relaxed);
            STILL.store(false, Relaxed);
            shared.lock().unwrap().session.auto_cart = None;
            if let Some(r) = run.restore {
                r.put_back(bot);
            }
            run.outline.reset();
            return hand;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            DRAWING.store(false, Relaxed);
            COMMITTED.store(false, Relaxed);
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
    let shooting = matches!(run.spot, Some(Spot::Cart(_)));
    COMMITTED.store(
        placed || shooting || run.restore.is_some() || now < run.turn_ends,
        Relaxed,
    );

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

struct Stock {
    rail: Option<u8>,
    cart: Option<u8>,
    bow: Option<u8>,
}

impl Stock {
    fn read(shared: &SharedMutex, selected: u8) -> Stock {
        let st = shared.lock().unwrap();
        let bar = &st.session.hotbar;
        let item = |i: u8| bar.get(i as usize).map_or("", |x| x.item);
        let flame = |i: u8| {
            bar.get(i as usize).is_some_and(|x| {
                x.item == "bow" && x.extra.enchantments.iter().any(|(n, _)| n == "flame")
            })
        };
        Stock {
            rail: held_or_first(selected, |i| item(i) == "rail"),
            cart: held_or_first(selected, |i| item(i) == "tnt_minecart"),
            bow: held_or_first(selected, flame),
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
    },
    Cart {
        cell: BlockPos,
        aim: [f64; 3],
        hit: Option<BlockHitResult>,
    },
    Rail {
        cell: BlockPos,
        aim: [f64; 3],
        ready: bool,
    },
}

fn act(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) -> Button {
    let view = sent_view(bot);
    let motion = match (run.last_eye, view) {
        (Some(a), Some((b, _))) => [b[0] - a[0], b[1] - a[1], b[2] - a[2]],
        _ => [0.0; 3],
    };
    run.last_eye = view.map(|(eye, _)| eye);

    let drawn = use_ticks(ItemKind::Bow).filter(|_| run.drawing);
    if drawn.is_none() && (is_using_item() || super::eats(bot, shared)) {
        return Button::Hand;
    }
    let give_up = |run: &mut Run| {
        if drawn.is_some()
            && let Some(r) = run.restore.take()
        {
            r.put_back(bot);
        }
        Button::Idle
    };
    let in_grace = |run: &Run| drawn.is_some() && now - run.good <= DRAW_GRACE;
    if super::freecam::active()
        || crate::play::riding::hands_busy()
        || bot.is_mining()
        || crystal_aura::busy()
        || super::auto_anchor::working()
        || super::escape_web::busy()
    {
        run.acted = now - SLOT_HOLD;
        return give_up(run);
    }
    let Some(me) = Me::read(bot, shared) else {
        return give_up(run);
    };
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
    let slack = if matches!(run.spot, Some(Spot::Rail(_))) {
        RANGE_SLACK
    } else {
        0.0
    };
    let rail_range = rules.target_range + slack;
    let close = scene
        .feet()
        .any(|feet| distance(feet, me.body.feet) <= rail_range);
    let feedback = s.flag(setting::FEEDBACK);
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
    let stock = Stock::read(shared, me.selected);
    let arrows = has_ammo(bot, false);
    let stocked = stock.rail.is_some() && stock.cart.is_some() && stock.bow.is_some() && arrows;

    let mut carts = Vec::new();
    if stock.bow.is_some() && arrows {
        super::nearby::each(bot, |e| {
            if e.kind == EntityKind::TntMinecart {
                carts.push(Cart {
                    id: e.id,
                    body: Body::of(&e.physics.bounding_box),
                });
            }
        });
    }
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
        } else if stock.bow.is_some() && arrows && run.shot.is_none_or(|(_, shot)| shot < at) {
            carts.push(cart_on(cell));
        }
    }
    let in_range = carts
        .iter()
        .any(|c| box_distance(me.eye, c.body.min, c.body.max) <= reach);
    if !close && !in_range {
        return no_target(run);
    }
    let rails = stock.rail.filter(|_| stocked).and_then(|slot| {
        let inv = bot.component::<Inventory>().ok()?;
        inv.inventory_menu
            .slot(InteractionHand::Main.menu_slot(slot))
            .cloned()
    });
    let on_ground = bot.component::<Physics>().is_ok_and(|p| p.on_ground());
    let hold = run.sent.is_some_and(|(_, at)| {
        now - at < ARRIVE_TICKS
            || (now - at < HOLD_TICKS
                && carts.iter().any(|c| {
                    box_distance(me.eye, c.body.min, c.body.max) <= NEAR_SHOT.min(reach)
                        && scene.bound(&rules, c.body.feet) > 0.0
                }))
    });
    let asking = feedback && now >= run.next_why;
    let mut why: Option<String> = None;
    let plan = {
        let Ok(world) = bot.world() else {
            return give_up(run);
        };
        let w = world.read();
        let shot = Search {
            w: &w,
            scene: &scene,
            me: &me,
            rules: &rules,
            view,
            motion,
            on_ground,
            drawn,
            reach,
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
                let search = Search {
                    w: &w,
                    scene: &scene,
                    me: &me,
                    rules: &rules,
                    view,
                    motion,
                    on_ground,
                    drawn,
                    reach,
                };
                let plan = rails
                    .as_ref()
                    .and_then(|stack| search.spot(stack, run.spot));
                if asking && plan.is_none() && stocked {
                    why = Some(search.why());
                }
                plan.unwrap_or(Plan::Idle)
            }
        }
    };

    let plan = match plan {
        Plan::Cart { .. } | Plan::Rail { .. } if imprisons() && now >= run.turn_ends => {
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
        Plan::Idle => {
            if asking {
                run.next_why = now + crystal_aura::WHY_TICKS;
                if close && !stocked && why.is_none() {
                    why = Some(missing(&stock, arrows));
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
        Plan::Shoot { cart, aim, lands } => {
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
                run.next = now + SHOT_WAIT;
                run.shot = Some((cart.id, now));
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
            let Some(slot) = stock.bow.filter(|_| lands && now >= run.next) else {
                return Button::Busy;
            };
            if slot != me.selected {
                run.take_slot(bot, me.selected, slot, now);
            }
            if module_use_item(bot, shared, InteractionHand::Main)
                && use_ticks(ItemKind::Bow).is_some()
            {
                return Button::Draw;
            }
            run.next = now + RETRY_TICKS;
            Button::Busy
        }
        Plan::Cart { cell, aim, hit } => {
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
        Plan::Rail { cell, aim, ready } => {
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
    me: &'a Me,
    rules: &'a Rules,
    view: Option<([f64; 3], Look)>,
    motion: [f64; 3],
    on_ground: bool,
    drawn: Option<i32>,
    reach: f64,
}

impl Search<'_> {
    fn shot(&self, carts: Vec<Cart>) -> Option<Plan> {
        let mut best: Option<(f32, Cart, Option<(i32, Look)>)> = None;
        for cart in carts {
            if box_distance(self.me.eye, cart.body.min, cart.body.max) > self.reach {
                continue;
            }
            let target = centre(cart.body.min, cart.body.max);
            let solved = self.solve(&cart);
            if solved.is_none() && self.drawn.is_none() {
                continue;
            }
            let rules = self.powered(
                solved.map(|(draw, _)| draw).or(self.drawn).unwrap_or(DRAW),
                target,
            );
            let beat = best.as_ref().map_or(0.0, |b| b.0);
            if let Some(d) = self
                .scene
                .weigh(self.w, self.me, &rules, cart.body.feet, None, beat)
            {
                best = Some((d, cart, solved));
            }
        }
        let (_, cart, solved) = best?;
        let aim = solved.map(|(_, look)| {
            let dir = view_vector(look);
            std::array::from_fn(|i| self.me.eye[i] + dir[i] * FAR)
        });
        let draw = self.drawn.or(solved.map(|(draw, _)| draw)).unwrap_or(DRAW);
        let ripe = self
            .drawn
            .is_none_or(|ticks| ticks >= self.least_draw(&cart));
        let lands = ripe
            && self
                .view
                .is_some_and(|(eye, look)| self.meets(&self.arrow(eye, draw), look, &cart));
        Some(Plan::Shoot { cart, aim, lands })
    }

    fn least_draw(&self, cart: &Cart) -> i32 {
        let far = distance(self.me.eye, centre(cart.body.min, cart.body.max));
        (DRAW..projectile::MAX_DRAW)
            .find(|&draw| projectile::bow_speed(draw) * FLIGHT >= far)
            .unwrap_or(projectile::MAX_DRAW)
    }

    fn solve(&self, cart: &Cart) -> Option<(i32, Look)> {
        let target = centre(cart.body.min, cart.body.max);
        let least = self.least_draw(cart);
        let from = self.drawn.map_or(least, |ticks| (ticks + 1).max(least));
        (from..=from.max(projectile::MAX_DRAW)).find_map(|draw| {
            let arrow = self.arrow(self.me.eye, draw);
            let look = solve(&arrow, target)?;
            self.meets(&arrow, look, cart).then_some((draw, look))
        })
    }

    fn powered(&self, draw: i32, target: [f64; 3]) -> Rules {
        let m = self.motion;
        let speed = projectile::bow_speed(draw) + (m[0] * m[0] + m[1] * m[1] + m[2] * m[2]).sqrt();
        let drop = (self.me.eye[1] - target[1]).max(0.0);
        let speed = (speed * speed + 0.1 * drop).sqrt();
        let most = (TNT_MINECART_POWER + 1.5 * speed as f32).min(TNT_MINECART_MAX_POWER);
        Rules {
            self_power: most,
            ..*self.rules
        }
    }

    fn why(&self) -> String {
        let cells = self.cells();
        if cells.is_empty() {
            return crate::lang::tr!("modmsg.auto_cart.no_floor").to_string();
        }
        let spots: Vec<_> = cells
            .iter()
            .map(|&(_, cell)| (on_rail(cell), None))
            .collect();
        let least = cells
            .iter()
            .filter_map(|&(_, cell)| {
                let cart = cart_on(cell);
                self.solve(&cart)
                    .map(|(draw, _)| self.powered(draw, centre(cart.body.min, cart.body.max)))
            })
            .min_by(|a, b| a.self_power.total_cmp(&b.self_power));
        let Some(rules) = least else {
            return crate::lang::tr!("modmsg.auto_cart.far").to_string();
        };
        match self.scene.why(self.w, self.me, &rules, spots) {
            Some(why) => why.line("AutoCart", &rules),
            None => crate::lang::tr!("modmsg.auto_cart.hidden").to_string(),
        }
    }

    fn cells(&self) -> Vec<(bool, BlockPos)> {
        let mut cells: Vec<(bool, BlockPos)> = Vec::new();
        for feet in self.scene.feet() {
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
        Shot {
            flight: ARROW,
            origin: ARROW.origin(eye),
            speed: projectile::bow_speed(draw),
            shooter: self.motion,
            on_ground: self.on_ground,
        }
    }

    fn meets(&self, shot: &Shot, look: Look, cart: &Cart) -> bool {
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
            if self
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
        clip(
            &self.w.chunks,
            ClipContext {
                from: Vec3::new(from[0], from[1], from[2]),
                to: Vec3::new(
                    from[0] + dir[0] * len,
                    from[1] + dir[1] * len,
                    from[2] + dir[2] * len,
                ),
                block_shape_type: BlockShapeType::Collider,
                fluid_pick_type: FluidPickType::None,
                held_item: ItemKind::Air,
                entity: None,
            },
        )
        .miss
    }

    fn spot(&self, rails: &ItemStack, last: Option<Spot>) -> Option<Plan> {
        let mut cells: Vec<(bool, bool, f32, BlockPos)> = self
            .cells()
            .into_iter()
            .map(|(railed, cell)| {
                (
                    railed,
                    last == Some(Spot::Rail(cell)),
                    self.scene.bound(self.rules, on_rail(cell)),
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
                let (draw, _) = self.solve(&cart)?;
                let target = centre(cart.body.min, cart.body.max);
                self.scene.weigh(
                    self.w,
                    self.me,
                    &self.powered(draw, target),
                    on_rail(cell),
                    None,
                    0.0,
                )?;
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
                    let hit = self
                        .view
                        .and_then(|(eye, look)| click_on(self.w, eye, look, cell, REACH));
                    return Some(Plan::Cart { cell, aim, hit });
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
                Some(Plan::Rail {
                    cell,
                    aim: [at.x, at.y, at.z],
                    ready: lands_on(self.w, self.view, &clicks),
                })
            })
    }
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

fn missing(stock: &Stock, arrows: bool) -> String {
    let mut missing = Vec::new();
    if stock.rail.is_none() {
        missing.push("rail");
    }
    if stock.cart.is_none() {
        missing.push("tnt_minecart");
    }
    if stock.bow.is_none() {
        missing.push("bow (flame)");
    }
    if !arrows {
        missing.push("arrow");
    }
    crate::lang::trf!("modmsg.auto_cart.missing", missing.join(", "))
}
