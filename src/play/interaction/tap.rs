use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::LookDirection;
use azalea::movement::LastSentLookDirection;
use azalea_core::direction::Direction;
use azalea_core::hit_result::HitResult;
use azalea_core::position::Vec3;
use azalea_registry::builtin::ItemKind;

use super::{
    EntityTarget, EntityUse, HandStack, can_eat, entity_target, entity_use, hand_stack, is_bundle,
    item_path,
};
use crate::modules::sent;
use crate::session::{InteractionHand, SharedMutex, TapHold, TapRay};
use crate::util::mth::wrap_degrees;

static NTH: AtomicU32 = AtomicU32::new(0);
static HOLD: AtomicU8 = AtomicU8::new(DONE);
const ATTACK: u8 = 1;
const USE: u8 = 2;
const DONE: u8 = 3;

pub(crate) fn held_buttons(nth: u32) -> (bool, bool) {
    if NTH.load(Relaxed) != nth {
        return (false, false);
    }
    let hold = HOLD.load(Relaxed);
    (hold == ATTACK, hold == USE)
}

#[derive(Default)]
pub(super) struct Tap {
    pub hit: Option<HitResult>,
    pub look: Option<LookDirection>,
    pub attack_held: bool,
    pub attack_clicked: bool,
    pub use_held: bool,
    pub use_clicked: bool,
}

pub(super) fn take(bot: &Client, shared: &SharedMutex) -> Option<Tap> {
    let (held, clicked) = {
        let mut s = shared.lock().unwrap();
        let clicked = s.session.tap_clicked.take();
        let started = s.session.tap_started.take();
        let pressed = s.session.attack_clicked || s.session.use_clicked || s.session.script_attack;
        if s.screen_open || pressed {
            (None, None)
        } else {
            (s.session.tap_held.or(started), clicked)
        }
    };
    match held {
        Some(held) => hold(bot, held),
        None => click(bot, clicked?),
    }
}

fn click(bot: &Client, ray: TapRay) -> Option<Tap> {
    let aimed = aim(bot, ray)?;
    if matches!(aimed.hit, HitResult::Entity(_)) {
        return Some(Tap {
            hit: Some(aimed.hit),
            attack_clicked: true,
            ..Tap::default()
        });
    }
    let aims = |hand| hand_stack(bot, hand).is_some_and(|s| aimed_by_look(s.kind));
    let passes =
        aimed.hit.miss() || hand_stack(bot, InteractionHand::Main).is_none_or(|s| !s.use_on_ends);
    let by_look = aims(InteractionHand::Main) || (passes && aims(InteractionHand::Off));
    let look = by_look.then_some(aimed.look);
    Some(Tap {
        hit: Some(aimed.hit),
        look,
        use_clicked: true,
        ..Tap::default()
    })
}

fn hold(bot: &Client, held: TapHold) -> Option<Tap> {
    let aimed = aim(bot, held.ray)?;
    let first = NTH.load(Relaxed) != held.nth;
    if first {
        let stack = hand_stack(bot, InteractionHand::Main);
        let kind = if interacts(bot, &aimed.hit, stack.as_ref()) {
            DONE
        } else if stack.is_some_and(|s| used_by_holding(bot, &s)) {
            USE
        } else {
            ATTACK
        };
        HOLD.store(kind, Relaxed);
        NTH.store(held.nth, Relaxed);
    }
    match HOLD.load(Relaxed) {
        ATTACK => Some(Tap {
            hit: Some(aimed.hit),
            attack_held: true,
            ..Tap::default()
        }),
        USE => {
            let brush =
                hand_stack(bot, InteractionHand::Main).is_some_and(|s| s.kind == ItemKind::Brush);
            let hit = (!brush).then(|| {
                let at = aimed.hit.location();
                HitResult::new_miss(at, Direction::Up, at.into())
            });
            Some(Tap {
                hit,
                use_held: true,
                use_clicked: first,
                ..Tap::default()
            })
        }
        _ => first.then(|| Tap {
            hit: Some(aimed.hit),
            use_clicked: true,
            ..Tap::default()
        }),
    }
}

fn interacts(bot: &Client, hit: &HitResult, held: Option<&HandStack>) -> bool {
    let HitResult::Entity(e) = hit else {
        return false;
    };
    entity_target(bot, e.entity).is_some_and(|t| {
        let t = EntityTarget {
            has_riders: false,
            out_of_control_ticks: Some(0.0),
            ..t
        };
        entity_use(t, false, held.map(|s| s.kind)) != EntityUse::Pass
    })
}

fn used_by_holding(bot: &Client, stack: &HandStack) -> bool {
    if matches!(
        stack.kind,
        ItemKind::Bow | ItemKind::Crossbow | ItemKind::GoatHorn
    ) {
        return true;
    }
    stack.use_duration > 0
        && !is_bundle(stack.kind)
        && !item_path(stack.kind).ends_with("_sword")
        && (!stack.needs_appetite || can_eat(bot))
}

fn aimed_by_look(kind: ItemKind) -> bool {
    use ItemKind as I;
    let id = item_path(kind);
    matches!(
        kind,
        I::Bucket
            | I::WaterBucket
            | I::LavaBucket
            | I::PufferfishBucket
            | I::SalmonBucket
            | I::CodBucket
            | I::TropicalFishBucket
            | I::AxolotlBucket
            | I::TadpoleBucket
            | I::SulfurCubeBucket
            | I::GlassBottle
            | I::LilyPad
            | I::Frogspawn
            | I::Snowball
            | I::Egg
            | I::BlueEgg
            | I::BrownEgg
            | I::EnderPearl
            | I::ExperienceBottle
            | I::SplashPotion
            | I::LingeringPotion
            | I::WindCharge
            | I::FishingRod
    ) || id.ends_with("_boat")
        || id.ends_with("_raft")
        || id.ends_with("_spawn_egg")
}

struct Aimed {
    hit: HitResult,
    look: LookDirection,
}

fn aim(bot: &Client, ray: TapRay) -> Option<Aimed> {
    let body = bot.eye_position().ok()?;
    let (block_range, entity_range) = {
        let attrs = bot.component::<azalea::entity::Attributes>().ok()?;
        (
            attrs.block_interaction_range.calculate(),
            attrs.entity_interaction_range.calculate(),
        )
    };
    let yaw = bot.component::<LookDirection>().ok()?.y_rot();
    let eye = Vec3::new(ray.eye[0], ray.eye[1], ray.eye[2]);
    let past = block_range.max(entity_range) + eye.distance_squared_to(body).sqrt();
    let along = sent::look_at([0.0; 3], ray.dir);
    let hit = sent::pick_along(
        bot,
        eye,
        along,
        past,
        super::main_hand_kind(bot),
        &crate::play::riding::own_vehicle(bot),
    )?;

    let at = hit.location();
    let to = sent::look_at([body.x, body.y, body.z], [at.x, at.y, at.z]);
    let look = LookDirection::new(yaw + wrap_degrees(to.yaw - yaw), to.pitch);
    let reach = if matches!(hit, HitResult::Entity(_)) {
        entity_range
    } else {
        block_range
    };
    if !hit.miss() && at.closer_than(body, reach) {
        return Some(Aimed { hit, look });
    }
    let end = body + azalea::entity::view_vector(look) * block_range;
    Some(Aimed {
        hit: HitResult::new_miss(end, Direction::nearest(end - body), end.into()),
        look,
    })
}

static SENT: AtomicBool = AtomicBool::new(false);

pub(super) fn note_use_packet() {
    SENT.store(true, Relaxed);
}

pub(super) fn turned(bot: &Client, look: LookDirection, use_item: impl FnOnce()) {
    let swap = |to: LookDirection| {
        let mut ecs = bot.ecs.write();
        ecs.get_mut::<LookDirection>(bot.entity)
            .map(|mut l| std::mem::replace(&mut *l, to))
    };
    SENT.store(false, Relaxed);
    let camera = swap(look);
    use_item();
    if let Some(camera) = camera {
        swap(camera);
    }
    if SENT.load(Relaxed)
        && let Some(mut last) = bot.ecs.write().get_mut::<LastSentLookDirection>(bot.entity)
    {
        last.y_rot = look.y_rot();
        last.x_rot = look.x_rot();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thrown_and_poured_items_follow_the_finger() {
        for kind in [
            ItemKind::WaterBucket,
            ItemKind::OakBoat,
            ItemKind::PigSpawnEgg,
            ItemKind::EnderPearl,
        ] {
            assert!(aimed_by_look(kind), "{kind:?}");
        }
        for kind in [
            ItemKind::MilkBucket,
            ItemKind::Bow,
            ItemKind::Stone,
            ItemKind::OakStairs,
        ] {
            assert!(!aimed_by_look(kind), "{kind:?}");
        }
    }
}
