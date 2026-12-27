use std::sync::Mutex;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::block::BlockState;
use azalea::entity::inventory::Inventory;
use azalea_core::game_type::GameMode;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::BlockPos;
use azalea_inventory::components::Tool;
use azalea_registry::Registry;
use azalea_registry::builtin::{BlockKind, ItemKind};

use super::attribute_swap::level;
use super::hotbar::Restore;
use super::inventory_tweaks::ItemFilter;
use super::kill_aura::weapons::{Weapon, weapon_of};
use super::list::{BitList, Built, Entry};
use super::registry::{Id, auto_tool as setting, options};
use super::seed_xray::table::Kind;
use super::seed_xray::terrain::kind_of;
use super::{Edge, Phase, Store, hands, store};
use crate::lang::Key;
use crate::play::interaction::{game_mode, pov_block_hit, select_hotbar_slot};
use crate::session::{SharedMutex, SlotStack};

options! {
    pub enum ToolPrefer {
        None = "None",
        Fortune = "Fortune",
        SilkTouch = "Silk Touch",
    }
}

const QUICK: f32 = 2.0;

const TITLE: Key = Key::of("lists.tools.title");

static GROUPS: [Key; 1] = [Key::of("lists.tools.group")];

fn build() -> Built {
    let mut entries = Vec::new();
    let mut keys = Vec::new();
    for kind in (0u32..)
        .take_while(|&id| ItemKind::is_valid_id(id))
        .filter_map(<ItemKind as Registry>::from_u32)
    {
        let id = kind.to_str().trim_start_matches("minecraft:");
        if is_tool(id) {
            keys.push((kind.to_u32(), entries.len() as u32));
            entries.push(Entry {
                group: 0,
                label: id.to_string().into(),
                shown: Key::NONE,
                on: false,
                color: 0,
            });
        }
    }
    (entries, keys)
}

pub static TOOLS: BitList =
    BitList::new("auto_tool_tools", TITLE, 214.0, &GROUPS, false, &[], build);

static EDGE: Edge = Edge::new(Id::AutoTool);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    restore: Option<Restore>,
    judged: Option<Judged>,
}

impl Run {
    const IDLE: Run = Run {
        restore: None,
        judged: None,
    };
}

#[derive(Clone, Copy)]
struct Judged {
    pos: BlockPos,
    state: BlockState,
    held: u8,
    pick: Option<u8>,
    due: i64,
    worn: bool,
}

pub struct Press {
    pub down: bool,
    pub held: bool,
    pub clicked: bool,
    pub own: bool,
}

pub fn gate(
    bot: &Client,
    shared: &SharedMutex,
    hit: Option<&BlockHitResult>,
    press: Press,
) -> (bool, bool) {
    let pass = (press.held, press.clicked);
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return pass,
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            return pass;
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut run = RUN.lock().unwrap();
    if !press.down {
        run.judged = None;
        Restore::release(&mut run.restore, bot, now, true);
        return pass;
    }
    let Some(hit) = hit else {
        return pass;
    };
    if !(press.held || press.clicked) || stands_down(bot, s, now) {
        run.judged = None;
        return pass;
    }
    let (Some((pos, state)), Ok(held)) = (target(bot, hit, &press), bot.selected_hotbar_slot())
    else {
        run.judged = None;
        return pass;
    };

    let last = run.judged.take();
    let judged = match last {
        Some(j) if (j.pos, j.state, j.held) == (pos, state, held) => j,
        _ => {
            let Some((pick, worn)) = judge(bot, shared, s, state, held) else {
                return pass;
            };
            let due = match last {
                Some(j) if j.pick.is_some() && j.pick == pick => j.due,
                _ => now + s.num(setting::SWITCH_DELAY).max(0.0) as i64,
            };
            Judged {
                pos,
                state,
                held,
                pick,
                due,
                worn,
            }
        }
    };
    if let Some(slot) = judged.pick
        && now >= judged.due
    {
        if s.flag(setting::SWITCH_BACK) {
            Restore::take(&mut run.restore, bot, held, slot, now);
        } else {
            select_hotbar_slot(bot, slot);
        }
        return pass;
    }
    run.judged = Some(judged);
    if judged.worn { (false, false) } else { pass }
}

fn stands_down(bot: &Client, s: &Store, now: i64) -> bool {
    game_mode(bot).unwrap_or(GameMode::Survival) != GameMode::Survival
        || super::ATTACK_HOLDERS.iter().any(|&id| s.enabled(id))
        || super::pathfinder::mining()
        || hands::holder(now).is_some()
        || super::kill_aura::keeps_weapon()
        || bot.component::<AttackQueued>().is_ok()
}

fn target(bot: &Client, hit: &BlockHitResult, press: &Press) -> Option<(BlockPos, BlockState)> {
    let at = |pos: BlockPos| {
        let state = bot.world().ok()?.read().get_block_state(pos)?;
        (!state.is_air()).then_some((pos, state))
    };
    at(hit.block_pos).or_else(|| {
        if !(press.held && press.own) {
            return None;
        }
        at(pov_block_hit(bot, azalea::physics::clip::FluidPickType::None)?.block_pos)
    })
}

fn judge(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    state: BlockState,
    held: u8,
) -> Option<(Option<u8>, bool)> {
    let hotbar = shared.lock().unwrap().session.hotbar.clone();
    if hotbar.len() < 9 {
        return None;
    }
    let p = Prefs::read(s);
    let block = Block::of(state);
    let mut scores = [None; 9];
    let mut allowed = [false; 9];
    {
        let inv = bot.component::<Inventory>().ok()?;
        let menu = &inv.inventory_menu;
        let first = *menu.hotbar_slots_range().start();
        for i in 0..9 {
            let stack = &hotbar[i];
            if !is_tool(stack.item) {
                continue;
            }
            let Some(item) = menu.slot(first + i) else {
                continue;
            };
            let Some(tool) = item.get_component::<Tool>() else {
                continue;
            };
            allowed[i] = p.allows(item.kind());
            scores[i] = score(stack, rules(&tool, block.kind), &block, &p);
        }
    }
    let in_hand = &hotbar[held as usize];
    Some((
        choose(&scores, &allowed, held),
        is_tool(in_hand.item) && p.worn(in_hand),
    ))
}

fn choose(scores: &[Option<f64>; 9], allowed: &[bool; 9], held: u8) -> Option<u8> {
    let mut best: Option<(u8, f64)> = None;
    for i in 0..9 {
        if let Some(score) = scores[i]
            && allowed[i]
            && best.is_none_or(|(_, b)| score > b)
        {
            best = Some((i as u8, score));
        }
    }
    let (slot, score) = best?;
    scores[held as usize]
        .is_none_or(|h| score > h)
        .then_some(slot)
}

struct Block {
    kind: BlockKind,
    ore: bool,
    crop: bool,
}

impl Block {
    fn of(state: BlockState) -> Block {
        let kind = BlockKind::from(state);
        Block {
            kind,
            ore: kind_of(state).is_some_and(|k| !matches!(k, Kind::Debris)),
            crop: matches!(
                kind,
                BlockKind::Wheat
                    | BlockKind::Carrots
                    | BlockKind::Potatoes
                    | BlockKind::Beetroots
                    | BlockKind::NetherWart
            ),
        }
    }
}

struct Prefs {
    prefer: ToolPrefer,
    silk_ender_chest: bool,
    fortune_only: bool,
    keep: Option<f64>,
    filter: ItemFilter,
}

impl Prefs {
    fn read(s: &Store) -> Prefs {
        Prefs {
            prefer: s.choice(setting::PREFER),
            silk_ender_chest: s.flag(setting::SILK_ENDER_CHEST),
            fortune_only: s.flag(setting::FORTUNE_ONLY),
            keep: s
                .flag(setting::ANTI_BREAK)
                .then(|| f64::from(s.num(setting::KEEP)) / 100.0),
            filter: s.choice(setting::FILTER),
        }
    }

    fn allows(&self, kind: ItemKind) -> bool {
        match self.filter {
            ItemFilter::All => true,
            ItemFilter::Only => TOOLS.key_enabled(kind.to_u32()),
            ItemFilter::Except => !TOOLS.key_enabled(kind.to_u32()),
        }
    }

    fn worn(&self, stack: &SlotStack) -> bool {
        let max = f64::from(stack.max_damage);
        !stack.unbreakable
            && self
                .keep
                .is_some_and(|keep| max - f64::from(stack.damage) < max * keep)
    }
}

fn is_tool(item: &str) -> bool {
    item == "shears"
        || matches!(weapon_of(item), Some(w) if !matches!(w, Weapon::Mace | Weapon::Spear | Weapon::Trident))
}

fn rules(tool: &Tool, block: BlockKind) -> (f32, bool) {
    let (mut speed, mut correct) = (None, None);
    for rule in tool.rules.iter().filter(|r| r.blocks.contains(block)) {
        speed = speed.or(rule.speed);
        correct = correct.or(rule.correct_for_drops);
    }
    (
        speed.unwrap_or(tool.default_mining_speed),
        correct.unwrap_or(false),
    )
}

fn score(
    stack: &SlotStack,
    (speed, correct): (f32, bool),
    block: &Block,
    p: &Prefs,
) -> Option<f64> {
    let (fortune, silk) = (level(stack, "fortune"), level(stack, "silk_touch"));
    let quick = stack.item == "shears" || weapon_of(stack.item) == Some(Weapon::Sword);
    let made_for = correct || (quick && speed >= QUICK) || (p.fortune_only && block.crop);
    if p.worn(stack)
        || !made_for
        || (p.silk_ender_chest && block.kind == BlockKind::EnderChest && silk == 0)
        || (p.fortune_only && (block.ore || block.crop) && fortune == 0)
    {
        return None;
    }
    let preferred = match p.prefer {
        ToolPrefer::None => 0,
        ToolPrefer::Fortune => fortune,
        ToolPrefer::SilkTouch => silk,
    };
    let levels = level(stack, "unbreaking")
        + level(stack, "efficiency")
        + level(stack, "mending")
        + preferred;
    Some(f64::from(speed) * 1000.0 + f64::from(levels))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICKAXE: (f32, bool) = (8.0, true);

    fn stack(item: &'static str, damage: u16, enchants: &[(&str, i32)]) -> SlotStack {
        let mut st = SlotStack {
            item,
            count: 1,
            damage,
            max_damage: 1000,
            ..SlotStack::default()
        };
        st.extra.make_mut().enchantments =
            enchants.iter().map(|&(n, l)| (n.to_string(), l)).collect();
        st
    }

    fn block(kind: BlockKind) -> Block {
        Block::of(BlockState::from(kind))
    }

    fn prefs() -> Prefs {
        Prefs {
            prefer: ToolPrefer::Fortune,
            silk_ender_chest: true,
            fortune_only: false,
            keep: None,
            filter: ItemFilter::All,
        }
    }

    #[test]
    fn prefer_decides_between_equal_tools() {
        let (fortune, silk) = (
            stack("diamond_pickaxe", 0, &[("fortune", 3)]),
            stack("diamond_pickaxe", 0, &[("silk_touch", 1)]),
        );
        let ore = block(BlockKind::DiamondOre);
        let mut p = prefs();
        assert!(score(&fortune, PICKAXE, &ore, &p) > score(&silk, PICKAXE, &ore, &p));
        p.prefer = ToolPrefer::SilkTouch;
        assert!(score(&fortune, PICKAXE, &ore, &p) < score(&silk, PICKAXE, &ore, &p));
    }

    #[test]
    fn blocks_that_ask_for_an_enchantment() {
        let plain = stack("diamond_pickaxe", 0, &[]);
        let silk = stack("diamond_pickaxe", 0, &[("silk_touch", 1)]);
        let mut p = prefs();
        assert_eq!(
            score(&plain, PICKAXE, &block(BlockKind::EnderChest), &p),
            None
        );
        assert!(score(&silk, PICKAXE, &block(BlockKind::EnderChest), &p).is_some());
        assert!(score(&plain, PICKAXE, &block(BlockKind::CoalOre), &p).is_some());
        p.fortune_only = true;
        assert_eq!(score(&plain, PICKAXE, &block(BlockKind::CoalOre), &p), None);
        assert!(score(&plain, PICKAXE, &block(BlockKind::AncientDebris), &p).is_some());
        let hoe = stack("diamond_hoe", 0, &[("fortune", 1)]);
        assert!(score(&hoe, (1.0, false), &block(BlockKind::Wheat), &p).is_some());
    }

    #[test]
    fn swords_and_shears_by_speed() {
        let p = prefs();
        let sword = stack("iron_sword", 0, &[]);
        assert!(score(&sword, (f32::MAX, false), &block(BlockKind::Bamboo), &p).is_some());
        assert_eq!(
            score(&sword, (1.5, false), &block(BlockKind::OakLeaves), &p),
            None
        );
        assert!(
            score(
                &stack("shears", 0, &[]),
                (5.0, false),
                &block(BlockKind::WhiteWool),
                &p
            )
            .is_some()
        );
        assert_eq!(
            score(
                &stack("wooden_pickaxe", 0, &[]),
                (2.0, false),
                &block(BlockKind::DiamondOre),
                &p
            ),
            None
        );
    }

    #[test]
    fn worn_tools_are_left_out() {
        let mut p = prefs();
        let tool = stack("diamond_pickaxe", 901, &[]);
        assert!(score(&tool, PICKAXE, &block(BlockKind::Stone), &p).is_some());
        p.keep = Some(0.1);
        assert_eq!(score(&tool, PICKAXE, &block(BlockKind::Stone), &p), None);
        assert!(!p.worn(&stack("diamond_pickaxe", 900, &[])));
    }

    #[test]
    fn the_held_slot_stays_unless_beaten() {
        let mut scores = [None; 9];
        scores[2] = Some(8000.0);
        scores[5] = Some(8000.0);
        let all = [true; 9];
        assert_eq!(
            choose(&scores, &all, 0),
            Some(2),
            "the first of two equal ones"
        );
        assert_eq!(choose(&scores, &all, 5), None);
        let mut some = all;
        some[2] = false;
        assert_eq!(choose(&scores, &some, 0), Some(5));
        assert_eq!(
            choose(&scores, &some, 2),
            None,
            "a filtered tool in hand is the player's"
        );
        assert_eq!(choose(&[None; 9], &all, 0), None);
    }
}
