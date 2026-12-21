use std::sync::{Arc, PoisonError};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::inventory::{CloseContainerEvent, ContainerClickEvent};
use azalea_inventory::operations::{
    ClickOperation, PickupClick, QuickMoveClick, SwapClick, ThrowClick,
};
use azalea_inventory::{ItemStack, Menu};
use azalea_registry::builtin::MenuKind;
use mlua::{Error, Lua, Table, Value};

use super::api::Ctx;
use super::game::{Item, game_fn, item, whole};

const CLICKS_PER_TICK: u32 = 20;

const FILL_TICKS: u32 = 10;

fn kind(menu: &Menu) -> Option<MenuKind> {
    Some(match menu {
        Menu::Player(_) => return None,
        Menu::Generic9x1 { .. } => MenuKind::Generic9x1,
        Menu::Generic9x2 { .. } => MenuKind::Generic9x2,
        Menu::Generic9x3 { .. } => MenuKind::Generic9x3,
        Menu::Generic9x4 { .. } => MenuKind::Generic9x4,
        Menu::Generic9x5 { .. } => MenuKind::Generic9x5,
        Menu::Generic9x6 { .. } => MenuKind::Generic9x6,
        Menu::Generic3x3 { .. } => MenuKind::Generic3x3,
        Menu::Crafter3x3 { .. } => MenuKind::Crafter3x3,
        Menu::Anvil { .. } => MenuKind::Anvil,
        Menu::Beacon { .. } => MenuKind::Beacon,
        Menu::BlastFurnace { .. } => MenuKind::BlastFurnace,
        Menu::BrewingStand { .. } => MenuKind::BrewingStand,
        Menu::Crafting { .. } => MenuKind::Crafting,
        Menu::Enchantment { .. } => MenuKind::Enchantment,
        Menu::Furnace { .. } => MenuKind::Furnace,
        Menu::Grindstone { .. } => MenuKind::Grindstone,
        Menu::Hopper { .. } => MenuKind::Hopper,
        Menu::Lectern { .. } => MenuKind::Lectern,
        Menu::Loom { .. } => MenuKind::Loom,
        Menu::Merchant { .. } => MenuKind::Merchant,
        Menu::ShulkerBox { .. } => MenuKind::ShulkerBox,
        Menu::Smithing { .. } => MenuKind::Smithing,
        Menu::Smoker { .. } => MenuKind::Smoker,
        Menu::CartographyTable { .. } => MenuKind::CartographyTable,
        Menu::Stonecutter { .. } => MenuKind::Stonecutter,
    })
}

fn slots(menu: &Menu) -> usize {
    match menu {
        Menu::Lectern { .. } => 1,
        _ => menu.len(),
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Open {
    id: i32,
    kind: MenuKind,
    title: String,
    slots: usize,
    player: Option<[usize; 2]>,
}

impl Open {
    fn of(inv: &Inventory) -> Option<Open> {
        let menu = inv.container_menu.as_deref()?;
        let slots = slots(menu);
        let rows = menu.player_slots_range();
        Some(Open {
            id: inv.id,
            kind: kind(menu)?,
            title: inv
                .container_menu_title
                .as_ref()
                .map(|t| t.to_string())
                .unwrap_or_default(),
            slots,
            player: (*rows.end() < slots).then(|| [rows.start() + 1, rows.end() + 1]),
        })
    }

    pub fn fill(&self, t: &Table) -> mlua::Result<()> {
        t.raw_set("id", self.id)?;
        t.raw_set("kind", self.kind.to_str())?;
        t.raw_set("title", self.title.as_str())?;
        t.raw_set("slots", self.slots)?;
        t.raw_set("playerfirst", self.player.map(|[first, _]| first))?;
        t.raw_set("playerlast", self.player.map(|[_, last]| last))
    }
}

#[derive(Default)]
pub(super) struct Watch(Option<Seen>);

struct Seen {
    open: Open,
    ticks: u32,
    told: bool,
}

impl Watch {
    pub fn poll(&mut self, bot: &Client) -> (Option<i32>, Option<Open>) {
        let now = bot
            .component::<Inventory>()
            .ok()
            .and_then(|inv| Open::of(&inv).map(|open| (open, inv.container_state_id != 0)));
        self.step(now)
    }

    fn step(&mut self, now: Option<(Open, bool)>) -> (Option<i32>, Option<Open>) {
        let mut closed = None;
        if self.0.as_ref().map(|s| &s.open) != now.as_ref().map(|(open, _)| open) {
            closed = self.0.take().filter(|s| s.told).map(|s| s.open.id);
        }
        let Some((open, filled)) = now else {
            return (closed, None);
        };
        let seen = self.0.get_or_insert(Seen {
            open,
            ticks: 0,
            told: false,
        });
        let opened = !seen.told && (filled || seen.ticks >= FILL_TICKS);
        seen.ticks += 1;
        seen.told |= opened;
        (closed, opened.then(|| seen.open.clone()))
    }
}

fn with_open<R>(bot: &Client, f: impl FnOnce(&Inventory, &Menu) -> R) -> Option<R> {
    let inv = bot.component::<Inventory>().ok()?;
    let menu = inv.container_menu.as_deref()?;
    Some(f(&inv, menu))
}

fn stack(bot: &Client, n: f64, what: &str) -> mlua::Result<Option<ItemStack>> {
    let n = whole(n, what)?;
    with_open(bot, |_, menu| {
        let i = index(n, menu, what)?;
        Ok(menu.slot(usize::from(i)).cloned().unwrap_or_default())
    })
    .transpose()
}

fn index(n: i64, menu: &Menu, what: &str) -> mlua::Result<u16> {
    let last = slots(menu);
    if n < 1 || n > last as i64 {
        return Err(Error::runtime(format!(
            "{what}: this container's slots are 1 to {last}, not {n}"
        )));
    }
    Ok(n as u16 - 1)
}

const ACTIONS: [&str; 6] = ["left", "right", "shift", "swap", "drop", "dropall"];

fn click(ctx: &Ctx, n: f64, action: Option<String>, hotbar: Option<f64>) -> mlua::Result<bool> {
    let what = "torch.container.click";
    let n = whole(n, what)?;
    let action = action.as_deref().unwrap_or("left");
    if !ACTIONS.contains(&action) {
        return Err(Error::runtime(format!(
            "{what}: `{action}` is not one of {}{}",
            ACTIONS.join(", "),
            super::api::suggest(action, &ACTIONS)
        )));
    }
    let target_slot = match hotbar.map(|h| whole(h, what)).transpose()? {
        _ if action != "swap" => 0,
        Some(h @ 1..=9) => h as u8 - 1,
        _ => {
            return Err(Error::runtime(format!(
                "{what}: swap takes a hotbar slot, 1 to 9"
            )));
        }
    };
    let bot = ctx.bot(what)?;
    let Some(at) = with_open(&bot, |inv, menu| {
        let lectern = matches!(menu, Menu::Lectern { .. });
        index(n, menu, what).map(|slot| (inv.id, slot, lectern))
    }) else {
        return Ok(false);
    };
    let (window_id, slot, lectern) = at?;
    if lectern && action == "shift" {
        return Ok(false);
    }
    {
        let mut game = ctx.game.lock().unwrap_or_else(PoisonError::into_inner);
        if game.clicks >= CLICKS_PER_TICK {
            return Ok(false);
        }
        game.clicks += 1;
    }
    let operation: ClickOperation = match action {
        "right" => PickupClick::Right { slot: Some(slot) }.into(),
        "shift" => QuickMoveClick::Left { slot }.into(),
        "swap" => SwapClick {
            source_slot: slot,
            target_slot,
        }
        .into(),
        "drop" => ThrowClick::Single { slot }.into(),
        "dropall" => ThrowClick::All { slot }.into(),
        _ => PickupClick::Left { slot: Some(slot) }.into(),
    };
    bot.ecs.write().trigger(ContainerClickEvent {
        entity: bot.entity,
        window_id,
        operation,
    });
    Ok(true)
}

pub(super) fn table(lua: &Lua, ctx: &Arc<Ctx>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set(
        "info",
        game_fn(lua, ctx, "torch.container.info", |lua, ctx, ()| {
            let bot = ctx.bot("torch.container.info")?;
            let open = bot
                .component::<Inventory>()
                .ok()
                .and_then(|inv| Open::of(&inv));
            let Some(open) = open else {
                return Ok(Value::Nil);
            };
            let t = lua.create_table()?;
            open.fill(&t)?;
            Ok(Value::Table(t))
        })?,
    )?;
    t.raw_set(
        "slot",
        game_fn(lua, ctx, "torch.container.slot", |lua, ctx, n: f64| {
            let what = "torch.container.slot";
            let found = stack(&ctx.bot(what)?, n, what)?;
            item(lua, found.as_ref().map(Item::of_stack).unwrap_or_default())
        })?,
    )?;
    t.raw_set(
        "carried",
        game_fn(lua, ctx, "torch.container.carried", |lua, ctx, ()| {
            let bot = ctx.bot("torch.container.carried")?;
            let held = with_open(&bot, |inv, _| Item::of_stack(&inv.carried));
            item(lua, held.unwrap_or_default())
        })?,
    )?;
    t.raw_set(
        "components",
        game_fn(
            lua,
            ctx,
            "torch.container.components",
            |lua, ctx, (n, opts): (f64, Option<Table>)| {
                let what = "torch.container.components";
                let raw = match &opts {
                    Some(o) => o.raw_get::<Option<bool>>("raw")?.unwrap_or(false),
                    None => false,
                };
                let bot = ctx.bot(what)?;
                match stack(&bot, n, what)? {
                    Some(found) => super::items::read_stack(lua, &bot, found, raw),
                    None => Ok(Value::Nil),
                }
            },
        )?,
    )?;
    t.raw_set(
        "click",
        game_fn(
            lua,
            ctx,
            "torch.container.click",
            |_, ctx, (n, action, hotbar): (f64, Option<String>, Option<f64>)| {
                click(ctx, n, action, hotbar)
            },
        )?,
    )?;
    t.raw_set(
        "close",
        game_fn(lua, ctx, "torch.container.close", |_, ctx, ()| {
            let bot = ctx.bot("torch.container.close")?;
            let Some(id) = with_open(&bot, |inv, _| inv.id) else {
                return Ok(false);
            };
            bot.ecs.write().trigger(CloseContainerEvent {
                entity: bot.entity,
                id,
            });
            Ok(true)
        })?,
    )?;
    t.set_readonly(true);
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chest(id: i32, title: &str) -> Open {
        Open {
            id,
            kind: MenuKind::Generic9x3,
            title: title.into(),
            slots: 63,
            player: Some([28, 63]),
        }
    }

    fn step(w: &mut Watch, now: Option<(Open, bool)>) -> (Option<i32>, Option<i32>) {
        let (closed, opened) = w.step(now);
        (closed, opened.map(|o| o.id))
    }

    #[test]
    fn an_open_waits_for_the_contents() {
        let mut w = Watch::default();
        assert_eq!(step(&mut w, None), (None, None));
        assert_eq!(step(&mut w, Some((chest(1, "a"), false))), (None, None));
        assert_eq!(step(&mut w, Some((chest(1, "a"), true))), (None, Some(1)));
        assert_eq!(step(&mut w, Some((chest(1, "a"), false))), (None, None));
        assert_eq!(step(&mut w, None), (Some(1), None));
        assert_eq!(step(&mut w, None), (None, None));
    }

    #[test]
    fn a_replaced_container_closes_first() {
        let mut w = Watch::default();
        step(&mut w, Some((chest(1, "a"), true)));
        assert_eq!(
            step(&mut w, Some((chest(2, "a"), true))),
            (Some(1), Some(2))
        );
        assert_eq!(
            step(&mut w, Some((chest(2, "b"), true))),
            (Some(2), Some(2))
        );
    }

    #[test]
    fn contents_that_never_arrive_open_it_late() {
        let mut w = Watch::default();
        let opened = (0..=FILL_TICKS)
            .filter(|_| step(&mut w, Some((chest(1, "a"), false))).1.is_some())
            .count();
        assert_eq!(opened, 1);
        let mut w = Watch::default();
        step(&mut w, Some((chest(1, "a"), false)));
        assert_eq!(step(&mut w, None), (None, None));
    }
}
