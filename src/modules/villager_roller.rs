use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use azalea::Client;
use azalea::block::BlockState;
use azalea::entity::metadata::{ItemItem, VillagerVillagerData};
use azalea::entity::{Attributes, Physics};
use azalea::interact::BlockStatePredictionHandler;
use azalea::mining::MineBlockPos;
use azalea::pathfinder::player_pos_to_block_pos;
use azalea::physics::collision::BlockWithShape;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::game_type::GameMode;
use azalea_core::hit_result::{BlockHitResult, HitResult};
use azalea_core::position::{BlockPos, Vec3};
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, EntityKind, ItemKind, VillagerProfession};

use super::auto_mine::shared::{
    EYE, REACH, best_tool, creative_tool, gate, is_fluid, sees, select_tool, state_at,
};
use super::auto_web::corners;
use super::chat_math::{GREEN, RED, show_local_spans};
use super::feedback::Feedback;
use super::outline::{Outline, block_box};
use super::pathfinder::{self, QuietGoal, QuietOpts, Travel};
use super::place::{self, Fired, Want, stock};
use super::registry::{Id, villager_roller as setting};
use super::sent::{box_distance, distance, outline_trace};
use super::{Edge, Phase, Store, delay_ticks, nearby, roll, store};
use crate::session::{
    CameraAim, ContainerKind, InvAction, MerchantOffer, MerchantOffers, SharedMutex,
};

const STALL: i64 = 200;
const CLICK_EVERY: i64 = 20;
const WALK_AGAIN: i64 = 20;
const ARRIVE: f64 = 0.3;
const PICKUP: f64 = 1.425 - ARRIVE;
const COLOR: u32 = 0x30FF_AA00;
const REFUSALS: u8 = 3;
const NEAR: f64 = 16.0;
const NAMED: usize = 8;

const OTHERS: [Id; 4] = [Id::AutoMine, Id::OreMiner, Id::AutoBuild, Id::AutoFarm];

static EDGE: Edge = Edge::new(Id::VillagerRoller);
static RUN: Mutex<Option<Run>> = Mutex::new(None);
static DRAWN: Mutex<Outline> = Mutex::new(Outline::new("villager_roller", true));
static LOOK_OUT: AtomicBool = AtomicBool::new(false);
static CLICK: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    store().enabled(Id::VillagerRoller)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn take_click() -> bool {
    CLICK.load(Relaxed) && CLICK.swap(false, Relaxed)
}

pub fn reset() {
    *RUN.lock().unwrap_or_else(PoisonError::into_inner) = None;
    LOOK_OUT.store(false, Relaxed);
    CLICK.store(false, Relaxed);
    draw(None);
}

fn draw(pos: Option<BlockPos>) {
    DRAWN
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .show(pos.map(block_box), COLOR);
}

const EXAMPLE: &str = "unbreaking 3 max 20";

fn mark(text: &str) -> String {
    format!("\u{a7}f\u{a7}n{}\u{a7}r", text.replace('\u{a7}', ""))
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Wanted {
    name: String,
    level: Option<i32>,
    max: Option<u32>,
}

fn parse(line: &str) -> Option<Wanted> {
    let line = line.trim().to_lowercase();
    let mut words: Vec<&str> = line
        .strip_prefix("minecraft:")
        .unwrap_or(&line)
        .split_whitespace()
        .collect();
    let mut max = None;
    if let [.., key, price] = words[..]
        && key == "max"
    {
        max = Some(price.parse().ok()?);
        words.truncate(words.len() - 2);
    }
    let level = words.last().and_then(|w| w.parse().ok());
    if level.is_some() {
        words.pop();
    }
    (!words.is_empty()).then(|| Wanted {
        name: words.join("_"),
        level,
        max,
    })
}

fn read_list(text: &str, server_has: impl Fn(&str) -> bool) -> Result<Vec<Wanted>, String> {
    let levels = crate::gui::tooltip::all_enchantments();
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let Some(w) = parse(line) else {
            return Err(crate::lang::trf!(
                "modmsg.villager_roller.bad_format",
                mark(line),
                mark(EXAMPLE)
            ));
        };
        let top = levels
            .iter()
            .find(|(id, _)| *id == w.name)
            .map(|(_, top)| *top);
        match (top, w.level) {
            (Some(top), Some(level)) if !(1..=top).contains(&level) => {
                return Err(crate::lang::trf!(
                    "modmsg.villager_roller.bad_level",
                    mark(line),
                    top
                ));
            }
            (Some(_), _) => {}
            (None, _) if server_has(&w.name) => {}
            (None, level) => {
                if ItemKind::from_str(&w.name).is_err() {
                    return Err(crate::lang::trf!(
                        "modmsg.villager_roller.bad_name",
                        mark(line),
                        mark(EXAMPLE)
                    ));
                }
                if level.is_some() {
                    return Err(crate::lang::trf!(
                        "modmsg.villager_roller.item_level",
                        mark(line),
                        mark(&format!("{} max 20", w.name.replace('_', " ")))
                    ));
                }
            }
        }
        out.push(w);
    }
    Ok(out)
}

impl Wanted {
    fn takes(&self, offer: &MerchantOffer) -> bool {
        let enchanted = offer
            .result
            .extra
            .enchantments
            .iter()
            .any(|(name, level)| *name == self.name && self.level.is_none_or(|l| *level >= l));
        let item = self.level.is_none() && offer.result.item == self.name;
        (enchanted || item) && self.max.is_none_or(|m| u32::from(offer.cost_a.count) <= m)
    }
}

impl std::fmt::Display for Wanted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name.replace('_', " "))?;
        if let Some(level) = self.level {
            write!(f, " {level}")?;
        }
        if let Some(max) = self.max {
            write!(f, " max {max}")?;
        }
        Ok(())
    }
}

fn searching(wanted: &[Wanted]) -> String {
    let named: Vec<String> = wanted
        .iter()
        .take(NAMED)
        .map(|w| mark(&w.to_string()))
        .collect();
    let named = named.join(", ");
    match wanted.len().saturating_sub(NAMED) {
        0 => crate::lang::trf!("modmsg.villager_roller.searching", named),
        more => crate::lang::trf!("modmsg.villager_roller.searching_more", named, more),
    }
}

fn describe(offer: &MerchantOffer) -> (String, String) {
    let sold = match offer.result.extra.enchantments.first() {
        Some((name, level)) => format!("{} {level}", name.replace('_', " ")),
        None => offer.result.item.replace('_', " "),
    };
    (
        sold,
        format!(
            "{} {}",
            offer.cost_a.count,
            offer.cost_a.item.replace('_', " ")
        ),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Break,
    Lose,
    Place,
    Gain,
    Open { first: bool },
    Close,
}

enum End {
    List(String),
    Found { sold: String, price: String },
    NoBreak,
    NoPlace,
    NoSight,
    NoItem,
    NotLost,
    NotGained,
    NotOpened,
    Locked,
    World,
}

struct Run {
    world: Option<azalea_world::WorldName>,
    pos: BlockPos,
    home: u8,
    lent: Option<u8>,
    target: Option<i32>,
    before: Vec<i32>,
    giving_up: bool,
    refused: u8,
    rolls: u32,
    stage: Stage,
    left: i64,
    rest: i64,
    turn: f32,
    aim: Option<[f64; 3]>,
    stand: Option<BlockPos>,
    walk: Option<BlockPos>,
    onto: bool,
    feedback: Feedback,
}

impl Run {
    fn go(&mut self, s: &Store, stage: Stage) {
        self.stage = stage;
        self.left = match stage {
            Stage::Lose | Stage::Place | Stage::Gain => (s.num(setting::TIMEOUT) * 20.0) as i64,
            Stage::Break | Stage::Open { .. } | Stage::Close => STALL,
        };
        self.rest = delay_ticks(s.range(setting::DELAY));
        let (lo, hi) = s.range(setting::TURN);
        self.turn = roll(lo, hi);
        self.aim = None;
        self.onto = false;
    }

    fn walk_to(&mut self, bot: &Client, goal: BlockPos) -> bool {
        if self.walk != Some(goal) {
            self.walk = Some(goal);
            let opts = QuietOpts {
                parkour: false,
                mining: false,
                placing: None,
            };
            pathfinder::goto_quiet(bot, QuietGoal::Block(goal), opts);
            return false;
        }
        matches!(
            pathfinder::travel_status(),
            Travel::Arrived | Travel::Failed | Travel::Idle
        )
    }

    fn stop_walk(&mut self, bot: &Client) {
        if self.walk.take().is_some() {
            pathfinder::cancel_quiet(bot);
        }
    }

    fn refuse(&mut self, s: &Store, again: Stage, end: End) -> Option<End> {
        self.refused += 1;
        if self.refused >= REFUSALS {
            return Some(end);
        }
        self.go(s, again);
        None
    }
}

struct Villager {
    id: i32,
    librarian: bool,
    level: u32,
    min: [f64; 3],
    max: [f64; 3],
}

fn villagers(bot: &Client, pos: BlockPos) -> Vec<Villager> {
    let centre = [
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    ];
    let mut out = Vec::new();
    nearby::each(bot, |e| {
        if e.kind != EntityKind::Villager {
            return;
        }
        let (min, max) = corners(&e.physics.bounding_box);
        if box_distance(centre, min, max) <= NEAR
            && let Some(data) = e.world.get::<VillagerVillagerData>(e.entity)
        {
            out.push(Villager {
                id: e.id,
                librarian: data.0.profession == VillagerProfession::Librarian,
                level: data.0.level,
                min,
                max,
            });
        }
    });
    out
}

fn villager_point(bot: &Client, eye: [f64; 3], v: &Villager) -> Option<[f64; 3]> {
    let reach = bot
        .component::<Attributes>()
        .ok()?
        .entity_interaction_range
        .calculate();
    let world = bot.world().ok()?;
    let world = world.read();
    let at = |x: f64, y: f64, z: f64| {
        let f = [x, y, z];
        std::array::from_fn::<f64, 3, _>(|i| v.min[i] + (v.max[i] - v.min[i]) * f[i])
    };
    [0.85, 0.6, 0.3]
        .into_iter()
        .flat_map(|y| {
            [(0.5, 0.5), (0.2, 0.2), (0.8, 0.2), (0.2, 0.8), (0.8, 0.8)].map(|(x, z)| at(x, y, z))
        })
        .find(|p| distance(eye, *p) < reach && outline_trace(&world, eye, *p).miss)
}

fn lectern_point(
    world: &azalea_world::World,
    eye: [f64; 3],
    pos: BlockPos,
    state: BlockState,
) -> Option<[f64; 3]> {
    let base = [f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)];
    state
        .outline_shape(pos)
        .to_aabbs()
        .iter()
        .filter_map(|b| {
            let (min, max) = corners(b);
            let hit = outline_trace(
                world,
                eye,
                std::array::from_fn(|i| base[i] + (min[i] + max[i]) * 0.5),
            );
            let at = [hit.location.x, hit.location.y, hit.location.z];
            (!hit.miss && hit.block_pos == pos && distance(eye, at) <= REACH).then_some(at)
        })
        .min_by(|a, b| distance(eye, *a).total_cmp(&distance(eye, *b)))
}

fn dropped(bot: &Client, pos: BlockPos) -> Option<Vec3> {
    let centre = [
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    ];
    let mut best: Option<(f64, Vec3)> = None;
    nearby::each(bot, |e| {
        if e.kind != EntityKind::Item
            || !e
                .world
                .get::<ItemItem>(e.entity)
                .is_some_and(|i| i.0.kind() == ItemKind::Lectern)
        {
            return;
        }
        let (min, max) = corners(&e.physics.bounding_box);
        let away = box_distance(centre, min, max);
        if away <= NEAR && best.is_none_or(|(d, _)| away < d) {
            let at = Vec3::new((min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5);
            best = Some((away, at));
        }
    });
    best.map(|(_, at)| at)
}

fn standable(world: &azalea_world::World, p: BlockPos) -> bool {
    let free = |p: BlockPos| {
        world
            .get_block_state(p)
            .is_some_and(|st| st.is_collision_shape_empty() && !is_fluid(st))
    };
    world
        .get_block_state(p.down(1))
        .is_some_and(|st| st.is_collision_shape_full())
        && free(p)
        && free(p.up(1))
}

fn spot(
    bot: &Client,
    pos: BlockPos,
    from: BlockPos,
    fits: impl Fn(BlockPos) -> bool,
) -> Option<BlockPos> {
    let world = bot.world().ok()?;
    let world = world.read();
    let mut best: Option<(i32, BlockPos)> = None;
    for (dx, dy, dz) in
        (-3..=3).flat_map(|x| (-1..=1).flat_map(move |y| (-3..=3).map(move |z| (x, y, z))))
    {
        let p = BlockPos::new(pos.x + dx, pos.y + dy, pos.z + dz);
        let away = (p.x - from.x).pow(2) + (p.y - from.y).pow(2) + (p.z - from.z).pow(2);
        if (dx, dz) != (0, 0)
            && best.is_none_or(|(d, _)| away < d)
            && fits(p)
            && standable(&world, p)
        {
            best = Some((away, p));
        }
    }
    best.map(|(_, p)| p)
}

fn clear_of(pos: BlockPos, p: BlockPos) -> bool {
    let eye = [
        f64::from(p.x) + 0.5,
        f64::from(p.y) + EYE,
        f64::from(p.z) + 0.5,
    ];
    let floor = [
        f64::from(pos.x) + 0.5,
        f64::from(pos.y),
        f64::from(pos.z) + 0.5,
    ];
    (p.x - pos.x).abs().max((p.z - pos.z).abs()) >= 2 && distance(eye, floor) <= REACH - ARRIVE
}

fn in_the_way(bot: &Client, pos: BlockPos) -> bool {
    let Ok(physics) = bot.component::<Physics>() else {
        return false;
    };
    let (min, max) = corners(&physics.bounding_box);
    let (lo, hi) = block_box(pos);
    (0..3).all(|i| min[i] < hi[i] && max[i] > lo[i])
}

fn looked_at(bot: &Client) -> Option<i32> {
    let entity = match bot.hit_result() {
        Ok(HitResult::Entity(e)) => e.entity,
        _ => return None,
    };
    bot.entity_component::<MinecraftEntityId>(entity)
        .ok()
        .map(|id| id.0)
}

fn lectern_at(bot: &Client, pos: BlockPos) -> bool {
    state_at(bot, pos).is_some_and(|st| st.as_block_kind() == BlockKind::Lectern)
}

fn world_name(bot: &Client) -> Option<azalea_world::WorldName> {
    bot.component::<azalea_world::WorldName>()
        .ok()
        .map(|n| n.clone())
}

fn wanted(bot: &Client, s: &Store) -> Result<Vec<Wanted>, String> {
    let server_has = |name: &str| {
        bot.world().is_ok_and(|w| {
            let w = w.read();
            crate::play::registry_ids::id_of(
                &w.registries,
                "enchantment",
                &format!("minecraft:{name}"),
            )
            .is_some()
        })
    };
    let wanted = read_list(&s.text(setting::TRADES), server_has)?;
    if wanted.is_empty() {
        return Err(crate::lang::tr!("modmsg.villager_roller.empty").to_string());
    }
    Ok(wanted)
}

fn start(bot: &Client, s: &Store, hit: Option<&BlockHitResult>) -> Result<(Run, String), String> {
    let wanted = wanted(bot, s)?;
    let Some(pos) = hit.map(|h| h.block_pos).filter(|p| lectern_at(bot, *p)) else {
        return Err(crate::lang::tr!("modmsg.villager_roller.no_lectern").to_string());
    };
    let mut run = Run {
        world: world_name(bot),
        pos,
        home: bot.selected_hotbar_slot().unwrap_or(0),
        lent: None,
        target: None,
        before: Vec::new(),
        giving_up: false,
        refused: 0,
        rolls: 0,
        stage: Stage::Break,
        left: 0,
        rest: 0,
        turn: 0.0,
        aim: None,
        stand: None,
        walk: None,
        onto: false,
        feedback: Feedback::NEW,
    };
    let centre = [
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    ];
    let near = villagers(bot, pos);
    let away = |v: &Villager| box_distance(centre, v.min, v.max);
    let closest = near.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
    let first = match closest {
        Some(v) if v.librarian && near.iter().filter(|v| v.librarian).count() == 1 => {
            if v.level > 1 {
                return Err(message(End::Locked, 0));
            }
            run.target = Some(v.id);
            Stage::Open { first: true }
        }
        _ => Stage::Break,
    };
    run.go(s, first);
    Ok((run, searching(&wanted)))
}

pub fn tick(bot: &Client, shared: &SharedMutex, hit: Option<&BlockHitResult>) -> bool {
    let s = store();
    let mut guard = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    match EDGE.poll(s) {
        Phase::Off => return false,
        Phase::Stopped => {
            finish(bot, shared, guard.take());
            return false;
        }
        Phase::Started => {
            for id in OTHERS.into_iter().filter(|id| s.enabled(*id)) {
                s.set_enabled(id, false);
                let name = super::registry::module(id).label();
                say(
                    shared,
                    GREEN,
                    &crate::lang::trf!("modmsg.villager_roller.switched_other_off", name),
                );
            }
            *guard = None;
        }
        Phase::Running => {
            if let Some(id) = OTHERS.into_iter().find(|id| s.enabled(*id)) {
                let name = super::registry::module(id).label();
                say(
                    shared,
                    RED,
                    &crate::lang::trf!("modmsg.villager_roller.switched_self_off", name),
                );
                s.set_enabled(Id::VillagerRoller, false);
                finish(bot, shared, guard.take());
                return false;
            }
        }
    }
    let Ok(eye) = bot.eye_position() else {
        publish(shared, None);
        return false;
    };
    let eye = [eye.x, eye.y, eye.z];

    if guard.is_none() {
        match start(bot, s, hit) {
            Ok((run, text)) => {
                say(shared, GREEN, &text);
                *guard = Some(run);
            }
            Err(why) => {
                s.set_enabled(Id::VillagerRoller, false);
                say(shared, RED, &why);
                return false;
            }
        }
    }
    let Some(run) = guard.as_mut() else {
        return false;
    };
    draw(s.flag(setting::RENDER).then_some(run.pos));

    let ours = matches!(run.stage, Stage::Open { .. } | Stage::Close) && {
        let st = shared.lock().unwrap();
        !st.session.dead
            && st.session.container_id != 0
            && st.session.container_kind == ContainerKind::Merchant
    };
    let end = if world_name(bot) != run.world {
        Err(End::World)
    } else if !ours && (gate(shared, false).is_none() || pathfinder::user_route()) {
        run.stop_walk(bot);
        publish(shared, None);
        return false;
    } else {
        run.left -= 1;
        run.rest -= 1;
        step(bot, shared, run, s, hit, eye, ours)
    };
    match end {
        Ok((aim, attack)) => {
            let turn = run.turn;
            publish(shared, aim.map(|aim| CameraAim { aim, turn }));
            attack
        }
        Err(end) => {
            let rolls = run.rolls;
            s.set_enabled(Id::VillagerRoller, false);
            finish(bot, shared, guard.take());
            let rgb = if matches!(end, End::Found { .. }) {
                GREEN
            } else {
                RED
            };
            say(shared, rgb, &message(end, rolls));
            false
        }
    }
}

type Step = Result<(Option<[f64; 3]>, bool), End>;

fn step(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    s: &Store,
    hit: Option<&BlockHitResult>,
    eye: [f64; 3],
    ours: bool,
) -> Step {
    const IDLE: Step = Ok((None, false));
    let pos = run.pos;
    let settled = !bot
        .component::<BlockStatePredictionHandler>()
        .is_ok_and(|h| h.is_predicting(pos));
    let stands = lectern_at(bot, pos);
    let late = run.left <= 0;
    match run.stage {
        Stage::Break => {
            if !stands {
                run.go(s, Stage::Lose);
                return IDLE;
            }
            run.before = villagers(bot, pos)
                .into_iter()
                .filter(|v| v.librarian)
                .map(|v| v.id)
                .collect();
            let state = state_at(bot, pos);
            let aim = state.and_then(|st| {
                let world = bot.world().ok()?;
                let world = world.read();
                let kept = run.aim.filter(|p| sees(&world.chunks, eye, pos, *p));
                kept.or_else(|| lectern_point(&world, eye, pos, st))
            });
            run.aim = aim;
            if late {
                return Err(if aim.is_none() {
                    End::NoSight
                } else {
                    End::NoBreak
                });
            }
            let selected = bot.selected_hotbar_slot().unwrap_or(run.home);
            if run.lent != Some(selected) {
                run.home = selected;
            }
            let tool = if bot
                .component::<GameMode>()
                .is_ok_and(|g| *g == GameMode::Creative)
            {
                creative_tool(bot, selected)
            } else if s.flag(setting::AUTO_TOOL) {
                state.and_then(|st| best_tool(bot, st))
            } else {
                Some(run.home)
            };
            if let Some(slot) = tool {
                run.lent = Some(slot);
            }
            let ready = select_tool(bot, tool);
            let mining = bot.is_mining()
                && bot.component::<MineBlockPos>().ok().and_then(|p| p.0) == Some(pos);
            if mining || (hit.is_none() && looked_at(bot).is_some()) {
                run.left = STALL;
            }
            let attack =
                ready && run.rest <= 0 && aim.is_some() && hit.is_some_and(|h| h.block_pos == pos);
            Ok((aim, attack))
        }
        Stage::Lose => {
            if !settled {
                return if late { Err(End::NoBreak) } else { IDLE };
            }
            if stands {
                return match run.refuse(s, Stage::Break, End::NoBreak) {
                    Some(end) => Err(end),
                    None => IDLE,
                };
            }
            let near = villagers(bot, pos);
            let jobless = |id: i32| near.iter().any(|v| v.id == id && !v.librarian);
            if let Some(id) = run.before.iter().copied().find(|&id| jobless(id)) {
                run.target = Some(id);
            } else if !run.before.is_empty() {
                if !late {
                    return IDLE;
                }
                run.giving_up = true;
            }
            run.refused = 0;
            run.go(s, Stage::Place);
            IDLE
        }
        Stage::Place => {
            if stands {
                run.stop_walk(bot);
                run.stand = None;
                run.go(s, Stage::Gain);
                return IDLE;
            }
            if late {
                return Err(if stock::count(bot, ItemKind::Lectern) == 0 {
                    End::NoItem
                } else {
                    End::NoPlace
                });
            }
            if s.flag(setting::CHASE) && stock::count(bot, ItemKind::Lectern) > 0 {
                if let Some(stand) = run.stand {
                    if !run.walk_to(bot, stand) {
                        return IDLE;
                    }
                    run.stop_walk(bot);
                    run.stand = None;
                }
                if in_the_way(bot, pos) {
                    let walking = shared.lock().unwrap().hand_move_keys != 0;
                    let feet = bot.position().ok().map(|p| player_pos_to_block_pos(p));
                    if run.rest <= 0
                        && !walking
                        && let Some(to) = run
                            .walk
                            .or_else(|| spot(bot, pos, feet?, |p| clear_of(pos, p)))
                        && run.walk_to(bot, to)
                    {
                        run.walk = None;
                        run.rest = WALK_AGAIN;
                    }
                    return IDLE;
                }
                if run.walk.is_some() {
                    run.stop_walk(bot);
                    run.rest = run.rest.max(2);
                }
            }
            let tool = best_tool(bot, BlockKind::Lectern.into());
            let empty = |h: u8| {
                shared
                    .lock()
                    .unwrap()
                    .session
                    .hotbar
                    .get(usize::from(h))
                    .is_none_or(|st| st.is_empty())
            };
            let spare = (0..9)
                .find(|h| empty(*h))
                .or_else(|| (0..9).find(|h| *h != run.home && Some(*h) != tool))
                .unwrap_or(0);
            let slot = match stock::hold(bot, ItemKind::Lectern, spare) {
                stock::Held::Ready(slot) => slot,
                stock::Held::Moving => return IDLE,
                stock::Held::Missing => {
                    let text = crate::lang::tr!("modmsg.villager_roller.waiting_item");
                    run.feedback
                        .status(shared, crate::client::tracking::client_ticks(), text);
                    let walking = shared.lock().unwrap().hand_move_keys != 0;
                    if s.flag(setting::CHASE)
                        && run.rest <= 0
                        && !walking
                        && let Some(at) = dropped(bot, pos)
                    {
                        if run.stand.is_none() {
                            run.stand = bot.position().ok().map(|p| player_pos_to_block_pos(p));
                        }
                        let onto = player_pos_to_block_pos(at);
                        let near = |v: f64, c: i32| (v - f64::from(c) - 0.5).abs() <= PICKUP;
                        let beside =
                            |p: BlockPos| p.y == onto.y && near(at.x, p.x) && near(at.z, p.z);
                        let from = run.stand.unwrap_or(onto);
                        let goal = if run.onto {
                            None
                        } else {
                            spot(bot, pos, from, beside)
                        };
                        let goal = run.walk.or(goal).unwrap_or(onto);
                        if run.walk_to(bot, goal) {
                            run.walk = None;
                            run.onto = !run.onto;
                            run.rest = WALK_AGAIN;
                        }
                    }
                    return IDLE;
                }
            };
            run.lent = Some(slot);
            let ready = select_tool(bot, Some(slot));
            let want = Want {
                cell: pos,
                state: None,
            };
            let click = bot.world().ok().and_then(|w| {
                place::candidates(
                    &w.read(),
                    eye,
                    REACH,
                    &ItemStack::new(ItemKind::Lectern, 1),
                    &want,
                    true,
                )
                .into_iter()
                .find(|c| !c.sneak)
            });
            let Some(click) = click else {
                return IDLE;
            };
            let lo = [f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)];
            let blocked = villagers(bot, pos)
                .iter()
                .any(|v| (0..3).all(|i| v.min[i] < lo[i] + 1.0 && v.max[i] > lo[i]));
            if ready
                && run.rest <= 0
                && !blocked
                && place::fire(bot, shared, &want, REACH) == Fired::Placed
            {
                run.go(s, Stage::Gain);
                return IDLE;
            }
            let Vec3 { x, y, z } = click.hit.location;
            Ok((Some([x, y, z]), false))
        }
        Stage::Gain => {
            if !settled {
                return if late { Err(End::NoPlace) } else { IDLE };
            }
            if !stands {
                return match run.refuse(s, Stage::Place, End::NoPlace) {
                    Some(end) => Err(end),
                    None => IDLE,
                };
            }
            if run.giving_up {
                return Err(End::NotLost);
            }
            run.refused = 0;
            let taker = villagers(bot, pos).into_iter().find(|v| {
                v.librarian
                    && run
                        .target
                        .map_or_else(|| !run.before.contains(&v.id), |id| id == v.id)
            });
            match taker {
                Some(v) => {
                    run.target = Some(v.id);
                    run.go(s, Stage::Open { first: false });
                    IDLE
                }
                None if late => Err(End::NotGained),
                None => IDLE,
            }
        }
        Stage::Open { first } => {
            if ours {
                let offers = {
                    let st = shared.lock().unwrap();
                    MerchantOffers::for_window(&st.session.merchant, st.session.container_id)
                        .cloned()
                };
                if let Some(offers) = offers {
                    let wanted = wanted(bot, s).map_err(End::List)?;
                    run.rolls += u32::from(!first);
                    if let Some(offer) = offers
                        .offers
                        .iter()
                        .find(|o| wanted.iter().any(|w| w.takes(o)))
                    {
                        let (sold, price) = describe(offer);
                        return Err(End::Found { sold, price });
                    }
                    if offers.xp > 0 || offers.level > 1 {
                        return Err(End::Locked);
                    }
                    if !first {
                        let text = crate::lang::trf!("modmsg.villager_roller.roll", run.rolls);
                        run.feedback
                            .event(shared, crate::client::tracking::client_ticks(), text);
                    }
                    shared
                        .lock()
                        .unwrap()
                        .session
                        .inv_actions
                        .push(InvAction::Close);
                    run.go(s, Stage::Close);
                    return IDLE;
                }
            }
            if late {
                return Err(End::NotOpened);
            }
            if ours {
                return IDLE;
            }
            let near = villagers(bot, pos);
            let Some(v) = near.iter().find(|v| Some(v.id) == run.target) else {
                return IDLE;
            };
            if run.rest <= 0 && looked_at(bot) == run.target {
                CLICK.store(true, Relaxed);
                run.rest = CLICK_EVERY;
            }
            Ok((villager_point(bot, eye, v), false))
        }
        Stage::Close => {
            if !ours {
                run.go(s, Stage::Break);
            } else if late {
                shared
                    .lock()
                    .unwrap()
                    .session
                    .inv_actions
                    .push(InvAction::Close);
                run.left = STALL;
            }
            IDLE
        }
    }
}

fn message(end: End, rolls: u32) -> String {
    match end {
        End::List(why) => why,
        End::Found { sold, price } => crate::lang::trf!(
            "modmsg.villager_roller.found",
            mark(&sold),
            mark(&price),
            rolls
        ),
        End::NoBreak => crate::lang::tr!("modmsg.villager_roller.no_break").to_string(),
        End::NoPlace => crate::lang::tr!("modmsg.villager_roller.no_place").to_string(),
        End::NoSight => crate::lang::tr!("modmsg.villager_roller.no_sight").to_string(),
        End::NoItem => crate::lang::tr!("modmsg.villager_roller.no_item").to_string(),
        End::NotLost => crate::lang::tr!("modmsg.villager_roller.not_lost").to_string(),
        End::NotGained => crate::lang::tr!("modmsg.villager_roller.not_gained").to_string(),
        End::NotOpened => crate::lang::tr!("modmsg.villager_roller.not_opened").to_string(),
        End::Locked => crate::lang::tr!("modmsg.villager_roller.locked").to_string(),
        End::World => crate::lang::tr!("modmsg.villager_roller.world").to_string(),
    }
}

fn finish(bot: &Client, shared: &SharedMutex, run: Option<Run>) {
    CLICK.store(false, Relaxed);
    draw(None);
    publish(shared, None);
    if let Some(mut run) = run {
        run.stop_walk(bot);
        if run
            .lent
            .is_some_and(|l| l != run.home && bot.selected_hotbar_slot().is_ok_and(|h| h == l))
        {
            crate::play::interaction::select_hotbar_slot(bot, run.home);
        }
    }
}

fn publish(shared: &SharedMutex, look: Option<CameraAim>) {
    if look.is_none() && !LOOK_OUT.load(Relaxed) {
        return;
    }
    LOOK_OUT.store(look.is_some(), Relaxed);
    let mut st = shared.lock().unwrap();
    if let Some(a) = look
        && super::freecam::active()
    {
        super::turn::body_step(&mut st, a.aim, a.turn);
    }
    st.session.villager_roller = look;
}

fn say(shared: &SharedMutex, rgb: u32, text: &str) {
    let spans = crate::text::parse_formatted_from(text, crate::text::Style::colored(rgb));
    show_local_spans(&mut shared.lock().unwrap().session, spans);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(name: &str, level: Option<i32>, max: Option<u32>) -> Option<Wanted> {
        Some(Wanted {
            name: name.into(),
            level,
            max,
        })
    }

    #[test]
    fn a_line_is_a_name_a_level_and_a_price() {
        assert_eq!(parse("mending"), wanted("mending", None, None));
        assert_eq!(parse(" Unbreaking 3 "), wanted("unbreaking", Some(3), None));
        assert_eq!(
            parse("fire aspect 2 max 20"),
            wanted("fire_aspect", Some(2), Some(20))
        );
        assert_eq!(
            parse("minecraft:bookshelf max 9"),
            wanted("bookshelf", None, Some(9))
        );
        assert_eq!(
            parse("fire_aspect 2 max 20").unwrap().to_string(),
            "fire aspect 2 max 20"
        );
        assert_eq!(parse("3"), None);
        assert_eq!(parse("mending max lots"), None);
    }

    #[test]
    fn a_line_that_can_never_match_is_refused() {
        let reads = |text: &str| read_list(text, |_| false).is_ok();
        assert!(reads("mending\n\nunbreaking 3 max 20\nbookshelf max 9"));
        assert!(!reads("mendig"));
        assert!(!reads("mending 5"));
        assert!(!reads("mending max lots"));
        assert!(!reads("bookshelf 9"));
    }

    #[test]
    fn an_offer_matches_on_level_and_price() {
        let mut offer = MerchantOffer::default();
        offer.result.item = "enchanted_book";
        offer
            .result
            .extra
            .make_mut()
            .enchantments
            .push(("unbreaking".into(), 3));
        offer.cost_a.count = 20;
        let takes = |line: &str| parse(line).unwrap().takes(&offer);
        assert!(takes("unbreaking"));
        assert!(takes("unbreaking 2"));
        assert!(takes("unbreaking 3 max 20"));
        assert!(!takes("unbreaking 3 max 19"));
        assert!(!takes("mending"));
        assert!(takes("enchanted book"));
    }
}
