use std::sync::Mutex;

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::entity::{LookDirection, view_vector};
use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea_core::direction::Direction;
use azalea_core::hit_result::{BlockHitResult, HitResult};
use azalea_core::position::{BlockPos, Vec3};
use azalea_inventory::ItemStack;
use azalea_registry::builtin::{BlockKind, ItemKind};

use super::outline::{Outline, block_box};
use super::registry::{Id, air_place as setting};
use super::{Edge, Phase, store};
use crate::play::interaction::{module_place_in, module_use_on};
use crate::session::{InteractionHand, SharedMutex};

const BOX_ARGB: u32 = 0x2DCC_0000;

static EDGE: Edge = Edge::new(Id::AirPlace);

static DRAWN: Mutex<Outline> = Mutex::new(Outline::new("air_place", false));

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Placeable {
    Block(BlockKind),
    Entity,
}

fn placeable(kind: ItemKind) -> Option<Placeable> {
    let id = kind.to_str().trim_start_matches("minecraft:");
    if matches!(kind, ItemKind::FireworkRocket | ItemKind::ArmorStand) || id.ends_with("_spawn_egg")
    {
        return Some(Placeable::Entity);
    }
    crate::items::placed::placed_block(id).map(Placeable::Block)
}

fn held_kind(bot: &Client, hand: InteractionHand) -> Option<ItemKind> {
    let inventory = bot.component::<Inventory>().ok()?;
    match inventory.get_equipment(hand.equipment())? {
        ItemStack::Present(data) => Some(data.kind),
        ItemStack::Empty => None,
    }
}

fn held(bot: &Client, hand: InteractionHand) -> Option<Placeable> {
    held_kind(bot, hand).and_then(placeable)
}

fn cell(bot: &Client, item: Placeable) -> Option<BlockPos> {
    let HitResult::Block(miss) = bot.hit_result().ok()? else {
        return None;
    };
    if !miss.miss {
        return None;
    }
    let s = store();
    let pos = if s.flag(setting::CUSTOM_RANGE) {
        let eye = bot.eye_position().ok()?;
        let look = view_vector(*bot.component::<LookDirection>().ok()?);
        let end = eye + look * f64::from(s.num(setting::RANGE));
        let world = bot.world().ok()?;
        let hit = clip(
            &world.read().chunks,
            ClipContext {
                from: eye,
                to: end,
                block_shape_type: BlockShapeType::Outline,
                fluid_pick_type: FluidPickType::None,
                held_item: ItemKind::Air,
                entity: None,
            },
        );
        if !hit.miss {
            return None;
        }
        BlockPos::from(end)
    } else {
        miss.block_pos
    };
    let state = bot.world().ok()?.read().get_block_state(pos)?;
    let item_block = match item {
        Placeable::Block(block) => block,
        Placeable::Entity => BlockKind::Air,
    };
    crate::play::placement::replaceable(state, item_block)
        .unwrap_or(false)
        .then_some(pos)
}

pub fn tick(bot: &Client) {
    let s = store();
    let phase = EDGE.poll(s);
    if phase == Phase::Off {
        return;
    }
    let mut drawn = DRAWN.lock().unwrap();
    match phase {
        Phase::Stopped => {
            drawn.clear();
            return;
        }
        Phase::Started => drawn.reset(),
        Phase::Off | Phase::Running => {}
    }
    let shown = if s.flag(setting::RENDER) {
        InteractionHand::BOTH
            .into_iter()
            .find_map(|hand| held(bot, hand))
            .and_then(|item| cell(bot, item))
    } else {
        None
    };
    drawn.show(shown.map(block_box), BOX_ARGB);
}

fn facing(y_rot: f32) -> Direction {
    const BY_QUARTER: [Direction; 4] = [
        Direction::South,
        Direction::West,
        Direction::North,
        Direction::East,
    ];
    BY_QUARTER[((y_rot / 90.0 + 0.5).floor() as i32 & 3) as usize]
}

pub fn use_on_air(
    bot: &Client,
    shared: &SharedMutex,
    hand: InteractionHand,
    gliding: bool,
) -> bool {
    if !store().enabled(Id::AirPlace) {
        return false;
    }
    let Some(item) = held(bot, hand) else {
        return false;
    };
    if gliding && held_kind(bot, hand) == Some(ItemKind::FireworkRocket) {
        return false;
    }
    let Some(pos) = cell(bot, item) else {
        return false;
    };
    let Some((_, look)) = super::sent::sent_view(bot) else {
        return false;
    };
    let hit = BlockHitResult {
        location: Vec3::new(
            f64::from(pos.x) + 0.5,
            f64::from(pos.y) + 0.5,
            f64::from(pos.z) + 0.5,
        ),
        miss: false,
        direction: facing(look.yaw).opposite(),
        block_pos: pos,
        inside: false,
        world_border: false,
    };
    match item {
        Placeable::Block(_) => {
            let sneak = shared.lock().unwrap().move_flags & crate::session::MOVE_SNEAK != 0;
            module_place_in(bot, shared, &hit, (look.pitch, look.yaw), sneak, hand)
        }
        Placeable::Entity => {
            module_use_on(bot, shared, &hit, hand);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn facing_follows_vanilla_quarters() {
        assert_eq!(facing(0.0), Direction::South);
        assert_eq!(facing(90.0), Direction::West);
        assert_eq!(facing(-90.0), Direction::East);
        assert_eq!(facing(180.0), Direction::North);
        assert_eq!(facing(-180.0), Direction::North);
        assert_eq!(facing(44.0), Direction::South);
        assert_eq!(facing(45.0), Direction::West);
        assert_eq!(facing(405.0), Direction::West);
    }

    #[test]
    fn placeables_are_meteors() {
        assert_eq!(
            placeable(ItemKind::Stone),
            Some(Placeable::Block(BlockKind::Stone))
        );
        assert_eq!(placeable(ItemKind::FireworkRocket), Some(Placeable::Entity));
        assert_eq!(placeable(ItemKind::ArmorStand), Some(Placeable::Entity));
        assert_eq!(placeable(ItemKind::PigSpawnEgg), Some(Placeable::Entity));
        assert_eq!(placeable(ItemKind::Apple), None);
    }
}
