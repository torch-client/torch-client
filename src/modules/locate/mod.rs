mod engine;
mod eyes;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::pathfinder::player_pos_to_block_pos;
use azalea_core::position::BlockPos;
use azalea_inventory::ItemStack;
use azalea_inventory::components::{LodestoneTracker, MapDecorations};
use azalea_registry::builtin::{BlockKind, ItemKind};
use simdnbt::owned::NbtTag;

use super::chat_math::{GREEN, RED, say, show_local_events};
use crate::play::dialog::Click;
use crate::renderer::dimension::{self, Dimension};
use crate::session::SharedMutex;
use crate::text::events::{Hover, SpanEvent};
use crate::text::{GRAY, Span, Style, WHITE, YELLOW};

pub use engine::available as engine_available;

pub const STRUCTURES: [&str; 52] = [
    "abandoned_camp_bamboo_jungle",
    "abandoned_camp_birch_forest",
    "abandoned_camp_cherry_grove",
    "abandoned_camp_dappled_forest",
    "abandoned_camp_flower_forest",
    "abandoned_camp_forest",
    "abandoned_camp_meadow",
    "abandoned_camp_old_growth_birch_forest",
    "abandoned_camp_old_growth_pine_taiga",
    "abandoned_camp_old_growth_spruce_taiga",
    "abandoned_camp_pale_garden",
    "abandoned_camp_savanna",
    "abandoned_camp_snowy_taiga",
    "abandoned_camp_sparse_jungle",
    "abandoned_camp_swamp",
    "abandoned_camp_taiga",
    "abandoned_camp_windswept_forest",
    "abandoned_camp_wooded_badlands",
    "ancient_city",
    "bastion_remnant",
    "buried_treasure",
    "desert_pyramid",
    "end_city",
    "fortress",
    "igloo",
    "jungle_pyramid",
    "mansion",
    "mineshaft",
    "mineshaft_mesa",
    "monument",
    "nether_fossil",
    "ocean_ruin_cold",
    "ocean_ruin_warm",
    "pillager_outpost",
    "ruined_portal",
    "ruined_portal_desert",
    "ruined_portal_jungle",
    "ruined_portal_mountain",
    "ruined_portal_nether",
    "ruined_portal_ocean",
    "ruined_portal_swamp",
    "shipwreck",
    "shipwreck_beached",
    "stronghold",
    "swamp_hut",
    "trail_ruins",
    "trial_chambers",
    "village_desert",
    "village_plains",
    "village_savanna",
    "village_snowy",
    "village_taiga",
];

pub const STRUCTURE_TAGS: [&str; 6] = [
    "abandoned_camp",
    "mineshaft",
    "ocean_ruin",
    "ruined_portal",
    "shipwreck",
    "village",
];

pub fn structure_id(word: &str) -> Option<String> {
    let (tag, bare) = match word.strip_prefix('#') {
        Some(rest) => ("#", rest),
        None => ("", word),
    };
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-' | '.' | '/'))
    };
    match bare.split_once(':') {
        Some((ns, path)) if ok(ns) && ok(path) => Some(format!("{tag}{bare}")),
        None if ok(bare) => Some(format!("{tag}minecraft:{bare}")),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    BuriedTreasure,
    Mansion,
    Monument,
    Stronghold,
    NetherFortress,
    EndCity,
}

impl Target {
    pub const ALL: [Target; 6] = [
        Target::BuriedTreasure,
        Target::Mansion,
        Target::Monument,
        Target::Stronghold,
        Target::NetherFortress,
        Target::EndCity,
    ];

    pub fn word(self) -> &'static str {
        match self {
            Target::BuriedTreasure => "buried_treasure",
            Target::Mansion => "mansion",
            Target::Monument => "monument",
            Target::Stronghold => "stronghold",
            Target::NetherFortress => "nether_fortress",
            Target::EndCity => "end_city",
        }
    }

    pub fn named(word: &str) -> Option<Target> {
        Target::ALL.into_iter().find(|t| t.word() == word)
    }

    pub fn structure(self) -> &'static str {
        match self {
            Target::BuriedTreasure => "minecraft:buried_treasure",
            Target::Mansion => "minecraft:mansion",
            Target::Monument => "minecraft:monument",
            Target::Stronghold => "minecraft:stronghold",
            Target::NetherFortress => "minecraft:fortress",
            Target::EndCity => "minecraft:end_city",
        }
    }

    fn decoration(self) -> Option<&'static str> {
        match self {
            Target::BuriedTreasure => Some("minecraft:red_x"),
            Target::Mansion => Some("minecraft:woodland_mansion"),
            Target::Monument => Some("minecraft:ocean_monument"),
            _ => None,
        }
    }

    fn blocks(self) -> &'static [BlockKind] {
        match self {
            Target::Monument => &[
                BlockKind::PrismarineBricks,
                BlockKind::SeaLantern,
                BlockKind::DarkPrismarine,
            ],
            Target::Stronghold => &[BlockKind::EndPortalFrame],
            Target::NetherFortress => &[
                BlockKind::NetherBricks,
                BlockKind::NetherBrickFence,
                BlockKind::NetherWart,
            ],
            Target::EndCity => &[
                BlockKind::PurpurBlock,
                BlockKind::PurpurPillar,
                BlockKind::PurpurSlab,
                BlockKind::PurpurStairs,
                BlockKind::EndStoneBricks,
                BlockKind::EndRod,
            ],
            _ => &[],
        }
    }

    fn dimension(self) -> Option<Dimension> {
        match self {
            Target::NetherFortress => Some(Dimension::Nether),
            Target::EndCity => Some(Dimension::End),
            _ => None,
        }
    }

    fn label(self) -> &'static str {
        use crate::lang::tr;
        match self {
            Target::BuriedTreasure => tr!("commands.locate.name.buried_treasure"),
            Target::Mansion => tr!("commands.locate.name.mansion"),
            Target::Monument => tr!("commands.locate.name.monument"),
            Target::Stronghold => tr!("commands.locate.name.stronghold"),
            Target::NetherFortress => tr!("commands.locate.name.nether_fortress"),
            Target::EndCity => tr!("commands.locate.name.end_city"),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Request {
    Find(Target),
    Seeded { structure: String, seed: i64 },
    Lodestone,
    Cancel,
}

static PENDING: Mutex<Option<Request>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn request(r: Request) {
    *PENDING.lock().unwrap_or_else(PoisonError::into_inner) = Some(r);
    BUSY.store(true, Relaxed);
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SeedSource {
    Typed,
    Cracker,
    SeedXray,
}

static SESSION_SEED: Mutex<Option<i64>> = Mutex::new(None);

pub fn set_session_seed(seed: Option<i64>) {
    *SESSION_SEED.lock().unwrap_or_else(PoisonError::into_inner) = seed;
}

pub fn seed() -> Option<(i64, SeedSource)> {
    if let Some(s) = *SESSION_SEED.lock().unwrap_or_else(PoisonError::into_inner) {
        return Some((s, SeedSource::Typed));
    }
    #[cfg(feature = "seed_cracker")]
    if let Some(s) = super::seed_cracker::found_seed() {
        return Some((s, SeedSource::Cracker));
    }
    super::seed_xray::setting_seed().map(|s| (s, SeedSource::SeedXray))
}

pub fn seed_mismatch(seed: i64) -> bool {
    let server = super::seed_xray::server_hash();
    server != 0 && server != crate::util::hash::obfuscate_seed(seed)
}

pub fn disconnected() {
    set_session_seed(None);
    eyes::cancel();
    engine::disconnected();
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    if !BUSY.load(Relaxed) {
        return;
    }
    let taken = PENDING
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if let Some(r) = taken {
        run(bot, shared, r);
    }
    let watching = eyes::tick(bot, shared);
    let searching = engine::tick(shared);
    if !watching
        && !searching
        && PENDING
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_none()
    {
        BUSY.store(false, Relaxed);
    }
}

fn run(bot: &Client, shared: &SharedMutex, r: Request) {
    match r {
        Request::Find(t) => find(bot, shared, t),
        Request::Seeded { structure, seed } => {
            let Some(feet) = feet(bot) else { return };
            engine::start(shared, seed, structure, dimension::current(), feet);
        }
        Request::Lodestone => lodestone(bot, shared),
        Request::Cancel => {
            let any = eyes::cancel() | engine::cancel();
            if any {
                say(shared, YELLOW, crate::lang::tr!("commands.locate.canceled"));
            } else {
                say(shared, GRAY, crate::lang::tr!("commands.locate.nothing"));
            }
        }
    }
}

fn feet(bot: &Client) -> Option<BlockPos> {
    bot.position().ok().map(player_pos_to_block_pos)
}

fn find(bot: &Client, shared: &SharedMutex, t: Target) {
    if let Some(want) = t.dimension()
        && dimension::current() != want
    {
        let text = match want {
            Dimension::Nether => crate::lang::tr!("commands.locate.need_nether"),
            _ => crate::lang::tr!("commands.locate.need_end"),
        };
        return say(shared, RED, text);
    }
    if let Some(decoration) = t.decoration() {
        match held_map_target(bot, decoration) {
            MapRead::Found(x, z) => return located(shared, t.label(), [x, 62, z], false),
            MapRead::NoMarker => {
                return say(
                    shared,
                    RED,
                    crate::lang::trf!("commands.locate.no_marker", t.label()),
                );
            }
            MapRead::NotHeld => {}
        }
    }
    match t {
        Target::BuriedTreasure | Target::Mansion => {
            let text = if t == Target::BuriedTreasure {
                crate::lang::tr!("commands.locate.need_treasure_map")
            } else {
                crate::lang::tr!("commands.locate.need_mansion_map")
            };
            say(shared, RED, text);
        }
        Target::Stronghold if eyes::in_hotbar(bot) => {
            eyes::arm();
            say(
                shared,
                WHITE,
                crate::lang::tr!("commands.locate.throw_first"),
            );
        }
        _ => scan(bot, shared, t),
    }
}

enum MapRead {
    Found(i32, i32),
    NoMarker,
    NotHeld,
}

fn held_map_target(bot: &Client, decoration: &str) -> MapRead {
    let Ok(inv) = bot.component::<Inventory>() else {
        return MapRead::NotHeld;
    };
    let ItemStack::Present(data) = inv.held_item() else {
        return MapRead::NotHeld;
    };
    if data.kind != ItemKind::FilledMap {
        return MapRead::NotHeld;
    }
    let Some(marks) = data.get_component::<MapDecorations>() else {
        return MapRead::NotHeld;
    };
    for (_, tag) in marks.decorations.iter() {
        let NbtTag::Compound(entry) = tag else {
            continue;
        };
        let kind = entry.string("type").map(|s| s.to_str());
        if kind.as_deref() == Some(decoration)
            && let (Some(x), Some(z)) = (entry.double("x"), entry.double("z"))
        {
            return MapRead::Found(x.floor() as i32, z.floor() as i32);
        }
    }
    MapRead::NoMarker
}

fn lodestone(bot: &Client, shared: &SharedMutex) {
    let held = bot
        .component::<Inventory>()
        .ok()
        .map(|inv| inv.held_item().clone());
    let Some(ItemStack::Present(data)) = held.filter(|s| s.kind() == ItemKind::Compass) else {
        return say(
            shared,
            RED,
            crate::lang::tr!("commands.locate.need_compass"),
        );
    };
    let Some(tracker) = data.get_component::<LodestoneTracker>() else {
        return say(
            shared,
            RED,
            crate::lang::tr!("commands.locate.not_lodestone"),
        );
    };
    let Some(target) = tracker.target.as_ref() else {
        return say(
            shared,
            RED,
            crate::lang::tr!("commands.locate.no_lodestone_target"),
        );
    };
    let p = target.pos;
    located(
        shared,
        crate::lang::tr!("commands.locate.name.lodestone"),
        [p.x, p.y, p.z],
        true,
    );
    let here = dimension_id();
    if target.dimension.to_string() != here {
        say(
            shared,
            GRAY,
            crate::lang::trf!("commands.locate.in_dimension", target.dimension),
        );
    }
}

fn dimension_id() -> &'static str {
    match dimension::current() {
        Dimension::Overworld => "minecraft:overworld",
        Dimension::Nether => "minecraft:the_nether",
        Dimension::End => "minecraft:the_end",
    }
}

fn scan(bot: &Client, shared: &SharedMutex, t: Target) {
    use crate::modules::esp::table::Merged;
    let Some(feet) = feet(bot) else { return };
    let wanted = t.blocks();
    let table = Merged::of_groups(1, |st| wanted.contains(&BlockKind::from(st)).then_some(0));
    let mut found = Vec::new();
    crate::modules::esp::sweep(bot, &table, [feet.x, feet.y, feet.z], None, &mut found);
    let d2 = |x: i32, y: i32, z: i32| {
        let d = [x - feet.x, y - feet.y, z - feet.z].map(i64::from);
        d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
    };
    let Some(near) = found.iter().min_by_key(|f| d2(f.x, f.y, f.z)) else {
        let text = match t {
            Target::Monument => crate::lang::tr!("commands.locate.no_monument"),
            Target::Stronghold => crate::lang::tr!("commands.locate.no_stronghold"),
            _ => {
                return say(
                    shared,
                    RED,
                    crate::lang::trf!("commands.locate.none_loaded", t.label()),
                );
            }
        };
        return say(shared, RED, text);
    };
    if found.len() < 3 {
        say(
            shared,
            YELLOW,
            crate::lang::trf!("commands.locate.few_blocks", found.len()),
        );
    }
    located(shared, t.label(), [near.x, near.y, near.z], true);
}

pub(super) fn located(shared: &SharedMutex, what: &str, at: [i32; 3], y_known: bool) {
    located_with(
        shared,
        crate::lang::trf!("commands.locate.located", what),
        at,
        y_known,
        None,
    );
}

fn located_with(
    shared: &SharedMutex,
    head: String,
    at: [i32; 3],
    y_known: bool,
    tail: Option<String>,
) {
    let y = if y_known {
        at[1].to_string()
    } else {
        "~".to_string()
    };
    let coords = format!("[{}, {y}, {}]", at[0], at[2]);
    let line = format!("{}goto {} {y} {}", super::commands::prefix(), at[0], at[2]);
    let hover = crate::lang::trf!("commands.locate.hover", line);
    let events = vec![SpanEvent {
        click: Some(Click::SuggestCommand(line)),
        hover: Some(Hover::Lines(vec![vec![Span::colored(hover, GRAY)]])),
        insertion: None,
    }];
    let mut style = Style::colored(GREEN);
    style.underline = true;
    style.event = 1;
    let mut spans = vec![
        Span::colored(head, WHITE),
        Span {
            text: coords,
            style,
        },
    ];
    if let Some(tail) = tail {
        spans.push(Span::colored(tail, WHITE));
    }
    let mut s = shared.lock().unwrap();
    show_local_events(&mut s.session, spans, Some(std::sync::Arc::from(events)));
}
