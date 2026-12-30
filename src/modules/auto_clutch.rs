use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};

use azalea::Client;
use azalea::block::fluid_state::{FluidKind, FluidState};
use azalea::entity::Physics;
use azalea::entity::dimensions::EntityDimensions;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::FallFlying;
use azalea::movement::LastSentInput;
use azalea::physics::collision::BlockWithShape;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_protocol::packets::game::ClientboundGamePacket;
use azalea_registry::Holder;
use azalea_registry::builtin::{BlockKind, EntityKind, ItemKind, SoundEvent};
use azalea_registry::tags;
use azalea_world::World;

use super::auto_mace::{self, Fallen, Smash};
use super::auto_web::{corners, ping_ticks};
use super::escape_web::Poured;
use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::hotbar::{Restore, held_or_first};
use super::outline::Box3;
use super::place::{self, Fired, Want, bucket};
use super::registry::{Id, auto_clutch as setting};
use super::scaffold::aim::WorldCells;
use super::sent::{Look, centre, ray_hits, sent_view, view_vector};
use super::steps::Walker;
use super::throws::{self, Aimer, Armed, ThrowRotate};
use super::turn::{DEADZONE, put_look, walk_keys};
use super::{Edge, MS_PER_TICK, Phase, Store, delay_ticks, store};
use crate::play::interaction::{is_using_item, swing_hand};
use crate::play::placement::{has_use_interaction, predict_bucket, predict_placed};
use crate::renderer::dimension::{Dimension, current};
use crate::session::{
    InteractionHand, MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SNEAK,
    MOVE_SPRINT, SharedMutex,
};
use crate::util::mth::wrap_degrees;

const REACH: f64 = 4.5;
const HIT_REACH: f64 = 3.0;
const SAFE_FALL: f64 = 3.0;
const GRAVITY: f64 = 0.08;
const DRAG: f64 = 0.98;
const CHARGE_SPEED: f64 = 1.5;
const BURST_LIFT: f64 = 0.25;
const BLAST: f64 = 2.4;
const DOWN: f32 = 90.0;
const GRACE: i64 = 40;
const LEAD: usize = 2;
const HORIZON: usize = 32;
const MARGIN: usize = 2;
const SLOWEST: f32 = 0.8;
const FALLING: f64 = 1.5;
const SETTLE: i64 = 3;
const SCOOP_TICKS: i64 = 100;
const BLIND_TICKS: i64 = 20;
const OVERLAP: f64 = 0.05;
const PAST: usize = 32;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Item {
    Water,
    Slime,
    Web,
    Wind,
    Hay,
    Bed,
}

const COUNT: usize = Item::Bed as usize + 1;

const ITEMS: [Item; COUNT] = [
    Item::Water,
    Item::Slime,
    Item::Web,
    Item::Wind,
    Item::Hay,
    Item::Bed,
];

impl Item {
    fn on(self, s: &Store) -> bool {
        s.flag(match self {
            Item::Water => setting::WATER,
            Item::Slime => setting::SLIME,
            Item::Web => setting::WEB,
            Item::Wind => setting::WIND,
            Item::Hay => setting::HAY,
            Item::Bed => setting::BED,
        })
    }

    fn is(self, kind: ItemKind) -> bool {
        match self {
            Item::Water => kind == ItemKind::WaterBucket,
            Item::Slime => kind == ItemKind::SlimeBlock,
            Item::Web => kind == ItemKind::Cobweb,
            Item::Wind => kind == ItemKind::WindCharge,
            Item::Hay => kind == ItemKind::HayBlock,
            Item::Bed => tags::items::BEDS.contains(&kind),
        }
    }

    fn solid(self) -> bool {
        matches!(self, Item::Slime | Item::Hay | Item::Bed)
    }

    fn clear(self) -> f64 {
        match self {
            Item::Water | Item::Wind => 0.0,
            Item::Slime | Item::Web | Item::Hay => 1.0,
            Item::Bed => 0.5625,
        }
    }

    fn left(self, fall: f64) -> f32 {
        match self {
            Item::Water | Item::Slime | Item::Web | Item::Wind => 0.0,
            Item::Hay => damage(fall - self.clear(), BlockKind::HayBlock),
            Item::Bed => damage(fall - self.clear(), BlockKind::RedBed),
        }
    }
}

fn damage(fall: f64, kind: BlockKind) -> f32 {
    let (reduced, modifier) = match kind {
        BlockKind::SlimeBlock => (fall, 0.0),
        BlockKind::HayBlock | BlockKind::HoneyBlock => (fall, 0.2),
        _ if tags::blocks::BEDS.contains(&kind) => (fall * 0.5, 1.0),
        _ => (fall, 1.0),
    };
    ((reduced + 1.0e-6 - SAFE_FALL) * modifier).floor().max(0.0) as f32
}

static EDGE: Edge = Edge::new(Id::AutoClutch);

static BURST: AtomicI64 = AtomicI64::new(i64::MIN);
static BUSY: AtomicBool = AtomicBool::new(false);
static LOOK_OUT: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    job: Option<Job>,
    want: Option<Look>,
    aimer: Aimer,
    restore: Option<Restore>,
    back_at: i64,
    fallen: Fallen,
    fall: f64,
    used: bool,
    failed: [bool; COUNT],
    lost: bool,
    told: bool,
    past: [f64; PAST],
    impact: Option<(f64, i64)>,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        want: None,
        aimer: Aimer::IDLE,
        restore: None,
        back_at: 0,
        fallen: Fallen::NEW,
        fall: 0.0,
        used: false,
        failed: [false; COUNT],
        lost: false,
        told: false,
        past: [f64::NEG_INFINITY; PAST],
        impact: None,
        feedback: Feedback::NEW,
    };

    fn track(&mut self, now: i64, y: f64, settled: bool, ping: i64) {
        let at = |tick: i64| tick.rem_euclid(PAST as i64) as usize;
        self.past[at(now)] = y;
        if BURST.swap(i64::MIN, Relaxed) != i64::MIN {
            let back = ping.clamp(0, PAST as i64 - 1);
            let top = (0..=back).map(|i| self.past[at(now - i)]).fold(y, f64::max);
            self.impact = Some((top, now));
        } else if settled && self.impact.is_some_and(|(_, set)| now - set >= GRACE) {
            self.impact = None;
        }
    }
}

#[derive(Clone, Copy)]
struct Job {
    item: Item,
    look: Look,
    armed: Option<Armed>,
    poured: Option<Poured>,
    blind: i64,
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoClutch)
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn packet(packet: &ClientboundGamePacket) {
    if enabled()
        && let ClientboundGamePacket::Explode(p) = packet
        && p.player_knockback.is_some()
        && matches!(
            p.explosion_sound,
            Holder::Reference(SoundEvent::EntityWindChargeWindBurst)
        )
    {
        BURST.store(crate::client::tracking::client_ticks(), Relaxed);
    }
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let want = run.want;
    if want.is_none() && auto_mace::engaged() {
        run.aimer.let_go();
        return None;
    }
    let (sent_yaw, sent_pitch, flags) = run.aimer.steer_to(
        bot,
        Look { yaw, pitch },
        flags,
        store().choice(setting::ROTATE),
        want,
    )?;
    Some((sent_yaw, sent_pitch, walk_keys(flags, yaw, sent_yaw, true)))
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            BUSY.store(false, Relaxed);
            LOOK_OUT.store(false, Relaxed);
            shared.lock().unwrap().session.auto_clutch = None;
            return;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            BURST.store(i64::MIN, Relaxed);
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    run.want = None;
    let state = bot.component::<Physics>().map(|p| {
        (
            p.bounding_box.min.y,
            p.velocity.y,
            p.on_ground(),
            p.is_in_water() || p.is_in_lava(),
        )
    });
    let Ok((y, speed, on_ground, wet)) = state else {
        return;
    };
    let gliding = bot.component::<FallFlying>().is_ok_and(|f| **f);
    run.track(now, y, on_ground || wet || gliding, ping_ticks(bot));
    let fall = run.fallen.count(bot);
    if on_ground || wet || fall < run.fall {
        run.used = false;
        run.failed = [false; COUNT];
        run.lost = false;
        run.told = false;
    }
    run.fall = fall;

    let falling = !on_ground && !wet && speed < 0.0 && fall >= FALLING;
    let idle = run.job.is_none() && run.restore.is_none() && run.aimer.settled();
    if !falling && idle && !LOOK_OUT.load(Relaxed) {
        BUSY.store(false, Relaxed);
        return;
    }

    let camera = throws::camera_look(shared);
    let before = run.job.take();
    run.job = match before {
        Some(job) if job.poured.is_some() && (run.used || !falling) => {
            scoop(bot, shared, s, run, job, on_ground || wet, now)
        }
        job if falling && !run.used => clutch(
            bot,
            shared,
            s,
            run,
            job.filter(|job| job.poured.is_none()),
            camera,
            now,
        ),
        _ => None,
    };
    if let Some(job) = before.filter(|_| run.job.is_none()) {
        run.back_at = now + delay_ticks(s.range(setting::BACK)).max(1);
        run.aimer.turn_back(job.look, now);
    }
    if run.job.is_none() && now >= run.back_at && !is_using_item() {
        Restore::release(&mut run.restore, bot, now, s.flag(setting::SWAP_BACK));
    }
    let busy = run.job.is_some() || run.restore.is_some();
    throws::hold_hand(&BUSY, Owner::Clutch, busy, now);

    let aim = run
        .aimer
        .camera_to(bot, camera, s.choice(setting::ROTATE), run.want, now);
    put_look(shared, &LOOK_OUT, aim, |s| &mut s.auto_clutch);
}

struct Scene {
    heights: Vec<f64>,
    eyes: Vec<[f64; 3]>,
    eye: f64,
    cells: Vec<BlockPos>,
    middle: Option<BlockPos>,
    fall: f64,
    harm: f32,
}

#[derive(Clone, Copy)]
struct Plan {
    item: Item,
    slot: Option<u8>,
    cell: BlockPos,
    look: Look,
    tick: usize,
    left: f32,
}

fn clutch(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    job: Option<Job>,
    camera: Look,
    now: i64,
) -> Option<Job> {
    let health = {
        let st = shared.lock().unwrap();
        let effects = &st.session.active_effects;
        if ["slow_falling", "levitation"]
            .iter()
            .any(|id| crate::play::mob_effects::has(effects, id))
        {
            return None;
        }
        st.session.health + st.session.health_display.absorption
    };
    if super::no_fall::enabled() || bot.is_mining() || !throws::allowed(bot, shared) {
        return None;
    }
    let scene = scene(bot, shared, run)?;
    if scene.harm < s.num(setting::MIN_DAMAGE) {
        return None;
    }
    let selected = bot.selected_hotbar_slot().ok()?;
    let held = ITEMS.map(|item| {
        let failed = run.failed[item as usize] || !item.on(s);
        if failed || (item == Item::Water && current() == Dimension::Nether) {
            None
        } else {
            find(bot, selected, item)
        }
    });
    let smash = auto_mace::smash(now);
    if let Smash::Ahead { by, entity } = smash {
        if by > now {
            return None;
        }
        return last_chance(bot, shared, s, run, &scene, &held, camera, entity, now);
    }
    if matches!(smash, Smash::Out(at) if now - at < ping_ticks(bot) + SETTLE)
        || hands::taken(Owner::Clutch, now, hands::ANY)
    {
        return None;
    }
    if held.iter().all(Option::is_none) {
        if !run.told && s.flag(setting::FEEDBACK) {
            run.told = true;
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.auto_clutch.missing"));
        }
        return None;
    }
    if job
        .and_then(|job| job.armed)
        .is_some_and(|armed| armed.lost(bot))
    {
        run.used = std::mem::replace(&mut run.lost, true);
        return None;
    }

    let (_, sent) = sent_view(bot)?;
    let turning = Turning::read(s, sent);
    let plans = plans(bot, &scene, &held, camera.yaw, &|item, k, look| {
        job.is_some_and(|job| job.item == item) || k >= turning.ticks(look)
    });
    let i = job
        .and_then(|job| plans.iter().position(|p| p.item == job.item))
        .or_else(|| {
            choose(
                &plans.iter().map(|p| p.left).collect::<Vec<_>>(),
                scene.harm,
                health,
            )
        })?;
    let plan = plans[i];
    let mut job = match job.filter(|job| job.item == plan.item) {
        Some(job) => job,
        None => {
            let (_, switch) = s.range(setting::SWITCH);
            let switch = (switch / MS_PER_TICK).ceil() as usize;
            if plan.tick > turning.ticks(plan.look) + switch + MARGIN {
                return None;
            }
            run.aimer.start(s.range(setting::TURN));
            Job {
                item: plan.item,
                look: camera,
                armed: None,
                poured: None,
                blind: 0,
            }
        }
    };
    run.want = Some(plan.look);
    let armed = match job.armed {
        Some(armed) => armed,
        None => {
            let switch = delay_ticks(s.range(setting::SWITCH)).min(plan.tick as i64);
            let armed = Armed::take(&mut run.restore, bot, selected, plan.slot, switch, now);
            job.armed = Some(armed);
            armed
        }
    };
    if plan.tick > 0 || now < armed.ready {
        return Some(job);
    }
    match click(bot, shared, &plan, armed) {
        Fired::Placed => done(shared, s, run, job, &plan, now),
        Fired::NotAimed => Some(job),
        Fired::Declined => {
            run.failed[plan.item as usize] = true;
            None
        }
    }
}

fn done(
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    mut job: Job,
    plan: &Plan,
    now: i64,
) -> Option<Job> {
    run.used = true;
    run.back_at = now + delay_ticks(s.range(setting::BACK)).max(1);
    if s.flag(setting::FEEDBACK) {
        let line = match plan.item {
            Item::Water => crate::lang::tr!("modmsg.auto_clutch.water"),
            Item::Slime => crate::lang::tr!("modmsg.auto_clutch.slime"),
            Item::Web => crate::lang::tr!("modmsg.auto_clutch.web"),
            Item::Wind => crate::lang::tr!("modmsg.auto_clutch.wind"),
            Item::Hay => crate::lang::tr!("modmsg.auto_clutch.hay"),
            Item::Bed => crate::lang::tr!("modmsg.auto_clutch.bed"),
        };
        run.feedback.event(shared, now, line);
    }
    if plan.item != Item::Water || !s.flag(setting::RESCOOP) {
        return None;
    }
    job.poured = Some(Poured::new(plan.cell, now));
    Some(job)
}

#[allow(clippy::too_many_arguments)]
fn last_chance(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    scene: &Scene,
    held: &[Option<(Option<u8>, ItemKind)>; COUNT],
    camera: Look,
    entity: azalea::ecs::entity::Entity,
    now: i64,
) -> Option<Job> {
    let (min, max) = corners(&bot.ecs.read().get::<Physics>(entity)?.bounding_box);
    let (eye, sent) = sent_view(bot)?;
    if ray_hits(eye, view_vector(sent), HIT_REACH, min, max)
        || hands::taken(Owner::Clutch, now, hands::ANY)
    {
        return None;
    }
    let plans = plans(bot, scene, held, camera.yaw, &|_, k, _| k == 0);
    let ready = plans.iter().find(|p| aims(bot, p, sent))?;
    let selected = bot.selected_hotbar_slot().ok()?;
    let armed = Armed::take(&mut run.restore, bot, selected, ready.slot, 0, now);
    if click(bot, shared, ready, armed) != Fired::Placed {
        return None;
    }
    let job = Job {
        item: ready.item,
        look: camera,
        armed: Some(armed),
        poured: None,
        blind: 0,
    };
    done(shared, s, run, job, ready, now)
}

fn aims(bot: &Client, plan: &Plan, look: Look) -> bool {
    if plan.item == Item::Wind {
        return throws::aimed(bot, DOWN);
    }
    let (Some((eye, _)), Ok(world)) = (sent_view(bot), bot.world()) else {
        return false;
    };
    let Some(kind) = kind_of(bot, plan.slot) else {
        return false;
    };
    puts(
        &world.read(),
        plan.item,
        &ItemStack::new(kind, 1),
        plan.cell,
        eye,
        look,
    )
}

fn scoop(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    mut job: Job,
    down: bool,
    now: i64,
) -> Option<Job> {
    let mut poured = job.poured?;
    if poured.age(now) >= SCOOP_TICKS || job.blind >= BLIND_TICKS {
        if s.flag(setting::FEEDBACK) {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.auto_clutch.left"));
        }
        return None;
    }
    if is_using_item() || bot.is_mining() {
        return Some(job);
    }
    if !throws::allowed(bot, shared) || job.armed.is_none_or(|armed| armed.lost(bot)) {
        return None;
    }
    let (source, aim) = poured.find(bot)?;
    if !source {
        return poured.expected(now).then_some(job);
    }
    run.want = aim;
    job.blind = if down && aim.is_none() {
        job.blind + 1
    } else {
        0
    };
    if down {
        poured.scoop(bot, shared, now);
    }
    job.poured = Some(poured);
    Some(job)
}

fn click(bot: &Client, shared: &SharedMutex, plan: &Plan, armed: Armed) -> Fired {
    let want = Want {
        cell: plan.cell,
        state: None,
    };
    match plan.item {
        Item::Water => {
            let fired = bucket::fire_pour(bot, &want, REACH);
            if fired == Fired::Placed {
                swing_hand(bot, shared, InteractionHand::Main);
            }
            fired
        }
        Item::Wind if !throws::aimed(bot, DOWN) => Fired::NotAimed,
        Item::Wind if armed.throw(bot, shared) => Fired::Placed,
        Item::Wind => Fired::Declined,
        Item::Slime | Item::Web | Item::Hay | Item::Bed => {
            place::fire_shown(bot, shared, &want, REACH)
        }
    }
}

fn find(bot: &Client, selected: u8, item: Item) -> Option<(Option<u8>, ItemKind)> {
    if item == Item::Wind {
        let (slot, cooling) = throws::find(bot, selected, ItemKind::WindCharge)?;
        return (!cooling).then_some((slot, ItemKind::WindCharge));
    }
    let slot = held_or_first(selected, |k| {
        kind_of(bot, Some(k)).is_some_and(|kind| item.is(kind))
    })?;
    Some((Some(slot), kind_of(bot, Some(slot))?))
}

fn kind_of(bot: &Client, slot: Option<u8>) -> Option<ItemKind> {
    let inv = bot.component::<Inventory>().ok()?;
    let menu = &inv.inventory_menu;
    let i = slot.map_or(45, |k| *menu.hotbar_slots_range().start() + usize::from(k));
    menu.slot(i)?.as_present().map(|data| data.kind)
}

struct Turning {
    sent: Look,
    step: Option<f32>,
}

impl Turning {
    fn read(s: &Store, sent: Look) -> Turning {
        let (slow, _) = s.range(setting::TURN);
        let step = (s.choice(setting::ROTATE) != ThrowRotate::Snap)
            .then_some(slow * MS_PER_TICK / 1000.0 * SLOWEST);
        Turning { sent, step }
    }

    fn ticks(&self, look: Look) -> usize {
        let off = wrap_degrees(look.yaw - self.sent.yaw)
            .abs()
            .max((look.pitch - self.sent.pitch).abs());
        match self.step {
            _ if off <= DEADZONE => 0,
            None => LEAD,
            Some(step) => LEAD - 1 + (off / step).ceil() as usize,
        }
    }
}

fn scene(bot: &Client, shared: &SharedMutex, run: &Run) -> Option<Scene> {
    let walker = Walker::read(bot, shared)?;
    let (_, sent) = sent_view(bot)?;
    let keys = keys(bot);
    let speed = bot.component::<Physics>().ok()?.velocity.y;
    let eye = f64::from(bot.component::<EntityDimensions>().ok()?.eye_height);
    let world = bot.world().ok()?;
    let w = world.read();
    let path = walker.path(&w, keys, sent.yaw, HORIZON);
    let feet: Vec<f64> = path.iter().map(|b| b.0[1]).collect();
    let n = landing(&feet, speed)?;
    let body = path[n];
    let (floor, blocks) = floor_under(&w, &body)?;
    if softened(&w, &path[..=n], floor) {
        return None;
    }
    let &(_, kind) = blocks.first()?;
    let total = run.fall + feet[0] - floor;
    let fall = run.impact.map_or(total, |(y, _)| total.min(y - floor));
    let mid = centre(body.0, body.1);
    let cells: Vec<BlockPos> = blocks.iter().map(|(pos, _)| pos.up(1)).collect();
    let (x, z) = (mid[0].floor() as i32, mid[2].floor() as i32);
    Some(Scene {
        heights: feet[..n].iter().map(|y| y - floor).collect(),
        eyes: path[..n]
            .iter()
            .map(|b| [centre(b.0, b.1)[0], b.0[1] + eye, centre(b.0, b.1)[2]])
            .collect(),
        eye,
        middle: cells.iter().copied().find(|c| c.x == x && c.z == z),
        cells,
        fall,
        harm: damage(fall, kind),
    })
}

fn keys(bot: &Client) -> u8 {
    let Ok(sent) = bot.component::<LastSentInput>() else {
        return 0;
    };
    let i = &sent.0;
    [
        (i.forward, MOVE_FORWARD),
        (i.backward, MOVE_BACK),
        (i.left, MOVE_LEFT),
        (i.right, MOVE_RIGHT),
        (i.jump, MOVE_JUMP),
        (i.shift, MOVE_SNEAK),
        (i.sprint, MOVE_SPRINT),
    ]
    .into_iter()
    .fold(0, |keys, (held, key)| if held { keys | key } else { keys })
}

fn landing(feet: &[f64], speed: f64) -> Option<usize> {
    let mut v = speed;
    for i in 1..feet.len() {
        if feet[i] - feet[i - 1] > v + 1.0e-7 {
            return Some(i);
        }
        v = (v - GRAVITY) * DRAG;
    }
    None
}

fn floor_under(w: &World, body: &Box3) -> Option<(f64, Vec<(BlockPos, BlockKind)>)> {
    let (min, max) = *body;
    let cells = |i: usize| (min[i] + OVERLAP).floor() as i32..=(max[i] - OVERLAP).floor() as i32;
    let feet = min[1].floor() as i32;
    let mut tops: Vec<(f64, BlockPos, BlockKind)> = Vec::new();
    for (x, z) in cells(0).flat_map(|x| cells(2).map(move |z| (x, z))) {
        for y in feet - 2..=feet {
            let pos = BlockPos::new(x, y, z);
            let Some(state) = w.get_block_state(pos) else {
                continue;
            };
            for part in state.collision_shape(pos).to_aabbs() {
                let over = |at: i32, lo: f64, hi: f64, i: usize| {
                    f64::from(at) + lo < max[i] - OVERLAP && f64::from(at) + hi > min[i] + OVERLAP
                };
                let top = f64::from(y) + part.max.y;
                if over(x, part.min.x, part.max.x, 0)
                    && over(z, part.min.z, part.max.z, 2)
                    && top <= min[1] + 0.01
                {
                    tops.push((top, pos, BlockKind::from(state)));
                }
            }
        }
    }
    let floor = tops.iter().map(|t| t.0).max_by(f64::total_cmp)?;
    tops.retain(|t| floor - t.0 < 1.0e-3);
    let mid = centre(min, max);
    let off =
        |pos: BlockPos| (f64::from(pos.x) + 0.5 - mid[0]).hypot(f64::from(pos.z) + 0.5 - mid[2]);
    tops.sort_by(|a, b| off(a.1).total_cmp(&off(b.1)));
    tops.dedup_by_key(|t| t.1);
    Some((
        floor,
        tops.into_iter().map(|(_, pos, kind)| (pos, kind)).collect(),
    ))
}

fn softened(w: &World, path: &[Box3], floor: f64) -> bool {
    let water = |pos: BlockPos| {
        w.get_block_state(pos)
            .is_some_and(|b| FluidState::from(b).kind == FluidKind::Water)
    };
    let resets = |pos: BlockPos| {
        w.get_block_state(pos)
            .is_some_and(|b| tags::blocks::FALL_DAMAGE_RESETTING.contains(&BlockKind::from(b)))
    };
    let on_the_way = path.windows(2).any(|step| {
        let mid = centre(step[1].0, step[1].1);
        let (x, z) = (mid[0].floor() as i32, mid[2].floor() as i32);
        (step[1].0[1].floor() as i32..=step[0].0[1].floor() as i32).any(|y| {
            let pos = BlockPos::new(x, y, z);
            water(pos) || resets(pos)
        })
    });
    let Some(&(min, max)) = path.last() else {
        return false;
    };
    let cells = |i: usize| (min[i] + OVERLAP).floor() as i32..=(max[i] - OVERLAP).floor() as i32;
    let y = (floor + 0.01).floor() as i32;
    on_the_way || cells(0).any(|x| cells(2).any(|z| water(BlockPos::new(x, y, z))))
}

fn plans(
    bot: &Client,
    scene: &Scene,
    held: &[Option<(Option<u8>, ItemKind)>; COUNT],
    yaw: f32,
    good: &dyn Fn(Item, usize, Look) -> bool,
) -> Vec<Plan> {
    let crowded = if held
        .iter()
        .zip(ITEMS)
        .any(|(h, item)| h.is_some() && item.solid())
    {
        crowded(bot, &scene.cells)
    } else {
        Vec::new()
    };
    let Ok(world) = bot.world() else {
        return Vec::new();
    };
    let w = world.read();
    ITEMS
        .into_iter()
        .zip(held)
        .filter_map(|(item, held)| {
            let (slot, kind) = (*held)?;
            let stack = ItemStack::new(kind, 1);
            let cells: Vec<BlockPos> = match item {
                Item::Web => scene.middle.into_iter().collect(),
                Item::Wind => scene.cells.first().copied().into_iter().collect(),
                Item::Water => {
                    let covered = scene
                        .cells
                        .iter()
                        .filter(|&&c| covered(&w, c))
                        .map(|c| c.up(1));
                    scene.cells.iter().copied().chain(covered).collect()
                }
                _ => scene
                    .cells
                    .iter()
                    .copied()
                    .filter(|c| !(item.solid() && crowded.contains(c)))
                    .collect(),
            };
            let (tick, cell, look) = window(item, &scene.heights, scene.eye)
                .into_iter()
                .find_map(|k| {
                    cells.iter().find_map(|&cell| {
                        let look = look_for(&w, item, &stack, cell, scene.eyes[k], yaw, &|look| {
                            good(item, k, look)
                        })?;
                        Some((k, cell, look))
                    })
                })?;
            Some(Plan {
                item,
                slot,
                cell,
                look,
                tick,
                left: item.left(scene.fall),
            })
        })
        .collect()
}

fn covered(w: &World, cell: BlockPos) -> bool {
    w.get_block_state(cell).is_some_and(|state| {
        BlockKind::from(state) != BlockKind::Air
            && state.collision_shape(cell).to_aabbs().is_empty()
    })
}

fn crowded(bot: &Client, cells: &[BlockPos]) -> Vec<BlockPos> {
    let mut out = Vec::new();
    super::nearby::each(bot, |e| {
        let small = matches!(
            e.kind,
            EntityKind::Item
                | EntityKind::ExperienceOrb
                | EntityKind::Arrow
                | EntityKind::SpectralArrow
                | EntityKind::WindCharge
        );
        if small {
            return;
        }
        let (min, max) = corners(&e.physics.bounding_box);
        for &cell in cells {
            let at = [cell.x, cell.y, cell.z].map(f64::from);
            if (0..3).all(|i| min[i] < at[i] + 1.0 && max[i] > at[i]) {
                out.push(cell);
            }
        }
    });
    out
}

fn window(item: Item, heights: &[f64], eye: f64) -> Vec<usize> {
    (0..heights.len())
        .filter(|&k| match item {
            Item::Wind => burst(heights, k, eye).is_some_and(|h| h - BURST_LIFT <= BLAST),
            _ => heights[k] > item.clear() && heights[k] + eye <= REACH,
        })
        .collect()
}

fn burst(heights: &[f64], k: usize, eye: f64) -> Option<f64> {
    let drop = match k {
        0 => heights[0] - heights.get(1)?,
        _ => heights[k - 1] - heights[k],
    };
    let ticks = ((heights[k] + eye) / (CHARGE_SPEED + drop.max(0.0)))
        .ceil()
        .max(1.0);
    heights.get(k + ticks as usize).copied()
}

fn choose(left: &[f32], harm: f32, health: f32) -> Option<usize> {
    left.iter().position(|&l| l < health).or_else(|| {
        let (i, &least) = left.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1))?;
        (least < harm).then_some(i)
    })
}

fn look_for(
    w: &World,
    item: Item,
    held: &ItemStack,
    cell: BlockPos,
    eye: [f64; 3],
    yaw: f32,
    good: &dyn Fn(Look) -> bool,
) -> Option<Look> {
    if item == Item::Wind {
        return Some(Look { yaw, pitch: DOWN }).filter(|&look| good(look));
    }
    let fits = |look: &Look| good(*look) && puts(w, item, held, cell, eye, *look);
    let over = |at: f64, cell: i32| (0.01..=0.99).contains(&(at - f64::from(cell)));
    if over(eye[0], cell.x) && over(eye[2], cell.z) {
        let down = [0.0, 90.0, -90.0, 180.0].map(|turn| Look {
            yaw: yaw + turn,
            pitch: DOWN,
        });
        if let Some(look) = down.into_iter().find(fits) {
            return Some(look);
        }
    }
    let want = Want { cell, state: None };
    let clicks = match item {
        Item::Water => bucket::pour_candidates(w, eye, REACH, ItemKind::WaterBucket, &want, true),
        _ => place::candidates(w, eye, REACH, held, &want, true),
    };
    clicks.into_iter().map(|click| click.look).find(fits)
}

fn puts(
    w: &World,
    item: Item,
    held: &ItemStack,
    cell: BlockPos,
    eye: [f64; 3],
    look: Look,
) -> bool {
    let tracer = WorldCells {
        world: w,
        item: BlockKind::Air,
    };
    let Some(hit) = tracer.trace(eye, look, REACH) else {
        return false;
    };
    if w.get_block_state(hit.block_pos)
        .is_none_or(has_use_interaction)
    {
        return false;
    }
    let (min_y, height) = (w.chunks.min_y(), w.chunks.height());
    let at = match item {
        Item::Water => predict_bucket(held, &hit, min_y, height, |at| w.get_block_state(at))
            .map(|(pos, _)| pos),
        _ => predict_placed(
            held,
            &hit,
            look.yaw,
            look.pitch,
            false,
            min_y,
            height,
            |at| w.get_block_state(at),
        )
        .map(|placed| placed.pos),
    };
    at == Some(cell)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EYE: f64 = 1.62;

    fn falling(from: f64, speed: f64) -> Vec<f64> {
        let (mut y, mut v) = (from, speed);
        let mut out = Vec::new();
        while y > 0.0 {
            out.push(y);
            y += v;
            v = (v - GRAVITY) * DRAG;
        }
        out
    }

    #[test]
    fn items_are_listed_in_order() {
        for (i, item) in ITEMS.into_iter().enumerate() {
            assert_eq!(item as usize, i);
        }
    }

    #[test]
    fn a_landing_is_where_the_fall_stops_short() {
        let mut feet = vec![10.0, 9.0];
        feet.push(9.0 + (-1.0 - GRAVITY) * DRAG);
        assert_eq!(landing(&feet, -1.0), None);
        feet.push(7.5);
        assert_eq!(landing(&feet, -1.0), Some(3));
    }

    #[test]
    fn damage_follows_the_block_landed_on() {
        assert_eq!(damage(3.0, BlockKind::Stone), 0.0);
        assert_eq!(damage(23.0, BlockKind::Stone), 20.0);
        assert_eq!(damage(23.0, BlockKind::HayBlock), 4.0);
        assert_eq!(damage(23.0, BlockKind::WhiteBed), 8.0);
        assert_eq!(damage(23.0, BlockKind::SlimeBlock), 0.0);
    }

    #[test]
    fn a_block_goes_down_in_reach_and_clear_of_the_player() {
        let heights = [4.0, 2.8, 1.5, 0.8, 0.3];
        assert_eq!(window(Item::Water, &heights, EYE), [1, 2, 3, 4]);
        assert_eq!(window(Item::Slime, &heights, EYE), [1, 2]);
        assert_eq!(window(Item::Web, &heights, EYE), [1, 2]);
        assert_eq!(window(Item::Bed, &heights, EYE), [1, 2, 3]);
    }

    #[test]
    fn a_very_fast_fall_can_step_over_the_window() {
        assert!(window(Item::Water, &[7.0, 3.3], EYE).is_empty());
        assert_eq!(window(Item::Water, &[6.0, 2.3], EYE), [1]);
    }

    #[test]
    fn a_wind_charge_bursts_with_the_player_near() {
        let heights = falling(12.0, -1.0);
        let ticks = window(Item::Wind, &heights, EYE);
        assert!(!ticks.is_empty());
        for k in ticks {
            let h = burst(&heights, k, EYE).unwrap();
            assert!(h > 0.0 && h - BURST_LIFT <= BLAST);
        }
        assert_eq!(burst(&heights, heights.len() - 1, EYE), None);
    }

    #[test]
    fn a_wind_charge_is_thrown_from_higher_up_than_water() {
        let heights = falling(30.0, -1.5);
        let first = |item| window(item, &heights, EYE).first().copied();
        assert!(first(Item::Wind).unwrap() < first(Item::Water).unwrap());
    }

    #[test]
    fn the_first_item_that_saves_goes_or_the_one_that_leaves_least() {
        assert_eq!(choose(&[10.0, 24.0], 50.0, 20.0), Some(0));
        assert_eq!(choose(&[24.0, 10.0], 50.0, 20.0), Some(1));
        assert_eq!(choose(&[24.0, 22.0], 50.0, 20.0), Some(1));
        assert_eq!(choose(&[50.0], 50.0, 20.0), None);
        assert_eq!(choose(&[], 50.0, 20.0), None);
    }

    #[test]
    fn a_turn_takes_its_ticks_and_none_when_there() {
        let sent = Look {
            yaw: 0.0,
            pitch: 0.0,
        };
        let down = Look {
            yaw: 0.0,
            pitch: 90.0,
        };
        assert_eq!(
            Turning {
                sent,
                step: Some(30.0)
            }
            .ticks(down),
            LEAD - 1 + 3
        );
        assert_eq!(Turning { sent, step: None }.ticks(down), LEAD);
        assert_eq!(
            Turning {
                sent: down,
                step: Some(30.0)
            }
            .ticks(down),
            0
        );
    }

    #[test]
    fn a_burst_counts_from_the_height_the_server_had() {
        let mut run = Run::IDLE;
        for (tick, y) in [(1, 70.0), (2, 68.0), (3, 66.0)] {
            run.track(tick, y, false, 0);
        }
        BURST.store(4, Relaxed);
        run.track(4, 64.0, false, 2);
        assert_eq!(run.impact, Some((68.0, 4)));
        run.track(5, 64.0, true, 2);
        assert!(run.impact.is_some());
        run.track(4 + GRACE, 64.0, true, 2);
        assert_eq!(run.impact, None);
    }
}
