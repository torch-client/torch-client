use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::entity::EntityKindComponent;
use azalea::entity::metadata::{AbstractLivingUsingItem, AbstractLivingUsingOffhand};
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::hit_result::HitResult;
use azalea_registry::builtin::EntityKind;

use super::hotbar::held_or_first;
use super::kill_aura::weapons::{Weapon, weapon_of};
use super::registry::{Id, shield_breaker as setting};
use super::{Edge, Phase, store};
use crate::session::{SESSION_EPOCH, SharedMutex};

static EDGE: Edge = Edge::new(Id::ShieldBreaker);
static BACK: Mutex<Option<Back>> = Mutex::new(None);

#[derive(Clone, Copy, Debug)]
struct Back {
    to: u8,
    from: u8,
    ticks: u32,
    epoch: u64,
}

pub fn tick(bot: &Client, shared: &SharedMutex, click: bool, crosshair: Option<&HitResult>) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Started => *BACK.lock().unwrap() = None,
        Phase::Stopped => {
            if let Some(back) = BACK.lock().unwrap().take() {
                swap_back(bot, back);
            }
            return;
        }
        Phase::Running => {}
    }

    {
        let mut slot = BACK.lock().unwrap();
        if let Some(back) = slot.as_mut() {
            if back.ticks > 0 {
                back.ticks -= 1;
            } else {
                let back = *back;
                *slot = None;
                swap_back(bot, back);
            }
        }
    }

    let target = if click {
        match crosshair {
            Some(HitResult::Entity(hit)) => Some(hit.entity),
            _ => None,
        }
    } else {
        None
    }
    .or_else(|| bot.component::<AttackQueued>().ok().map(|q| q.target));
    let Some(target) = target else {
        return;
    };

    let Ok(kind) = bot.entity_component::<EntityKindComponent>(target) else {
        return;
    };
    if s.flag(setting::ONLY_PLAYERS) && **kind != EntityKind::Player {
        return;
    }
    let using = bot
        .entity_component::<AbstractLivingUsingItem>(target)
        .is_ok_and(|u| u.0);
    if !using {
        return;
    }
    let off_hand = bot
        .entity_component::<AbstractLivingUsingOffhand>(target)
        .is_ok_and(|o| o.0);
    let Some(id) = bot
        .entity_component::<MinecraftEntityId>(target)
        .ok()
        .map(|id| id.0)
    else {
        return;
    };
    if !crate::play::criticals::shield_raised(id, using, off_hand) {
        return;
    }

    if BACK.lock().unwrap().is_some() {
        return;
    }
    let Ok(selected) = bot.selected_hotbar_slot() else {
        return;
    };
    let hotbar = shared.lock().unwrap().session.hotbar.clone();
    if selected > 8
        || hotbar.len() < 9
        || weapon_of(hotbar[selected as usize].item) == Some(Weapon::Axe)
    {
        return;
    }
    let Some(slot) = held_or_first(selected, |i| {
        weapon_of(hotbar[i as usize].item) == Some(Weapon::Axe)
    }) else {
        return;
    };
    if slot == selected {
        return;
    }

    crate::play::interaction::select_hotbar_slot(bot, slot);
    if s.flag(setting::SWAP_BACK) {
        *BACK.lock().unwrap() = Some(Back {
            to: selected,
            from: slot,
            ticks: s.num(setting::DELAY).max(0.0) as u32,
            epoch: SESSION_EPOCH.load(Relaxed),
        });
    }
}

fn swap_back(bot: &Client, back: Back) {
    if back.epoch != SESSION_EPOCH.load(Relaxed) {
        return;
    }
    if bot.selected_hotbar_slot().is_ok_and(|s| s == back.from) {
        crate::play::interaction::select_hotbar_slot(bot, back.to);
    }
}
