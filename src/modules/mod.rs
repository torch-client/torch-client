#![cfg_attr(not(feature = "click_gui"), allow(dead_code))]

pub mod aim_assist;
pub mod air_place;
pub mod animations;
pub mod array_list;
pub mod attribute_swap;
pub mod auto_anchor;
pub mod auto_armor;
pub mod auto_bow;
pub mod auto_cart;
pub mod auto_eat;
pub mod auto_mace;
pub mod auto_mine;
pub mod auto_sell;
pub mod auto_totem;
pub mod auto_walk;
pub mod auto_web;
pub mod auto_wind_charge;
pub mod basefinder;
pub mod better_tooltips;
pub mod boat_fly;
pub mod builder;
pub mod chams;
pub mod chat_math;
pub(crate) mod client_spoof;
pub mod commands;
pub mod coord_logger;
pub mod criticals;
pub mod crystal_aura;
pub mod crystal_macro;
pub mod dash;
#[cfg(feature = "click_gui")]
pub mod drop_items;
mod edge;
pub mod elytra_fly;
pub mod elytra_swap;
pub mod entities;
pub mod escape_web;
pub mod esp;
pub mod extra_hud;
#[cfg(feature = "click_gui")]
pub mod fake_player;
pub mod farmer;
mod feedback;
#[cfg(fight_log)]
pub mod fight_log;
pub mod flight;
pub mod freecam;
pub mod friends;
pub mod fullbright;
pub mod gamemode_notifier;
pub mod hidden;
pub mod hitboxes;
pub mod hooks;
pub mod hotbar;
pub mod hud_panels;
pub mod inventory_tweaks;
pub mod items;
pub mod kill_aura;
mod lead;
pub mod list;
#[cfg(feature = "click_gui")]
pub mod locate;
#[cfg(feature = "click_gui")]
pub mod login_manager;
pub mod logout_spots;
pub mod lunge_swap;
pub mod mace_kill;
pub mod mass_tpa;
pub mod message_aura;
pub mod nametags;
mod nearby;
pub mod new_chunks;
pub mod no_fall;
pub mod no_render;
pub mod ore_miner;
pub(crate) mod outline;
pub mod pathfinder;
pub mod pearl_catch;
#[cfg(feature = "click_gui")]
pub mod persist;
#[cfg(feature = "click_gui")]
pub mod profiles;
pub mod place;
pub mod player_esp;
pub mod reach;
pub mod registry;
pub mod replay_recorder;
pub mod safe_anchor;
pub mod scaffold;
#[cfg(lua_mods)]
pub mod script;
pub mod seed_cracker;
pub mod seed_xray;
pub(crate) mod sent;
pub mod shield_breaker;
pub mod sneak;
pub mod sound_esp;
pub mod spam;
pub mod special;
pub mod speed;
pub mod sprint;
pub mod sprint_reset;
#[cfg(feature = "click_gui")]
mod store;
#[cfg(not(feature = "click_gui"))]
#[path = "store_stub.rs"]
mod store;
pub mod throws;
pub mod triggerbot;
mod turn;
#[cfg(feature = "ui_utils")]
pub mod ui_utils;
#[cfg(all(feature = "click_gui", not(feature = "ui_utils")))]
#[path = "ui_utils_stub.rs"]
pub mod ui_utils;
mod value;
pub mod vclip;
pub mod velocity;
#[cfg(feature = "world_download")]
pub mod world_download;
pub mod viewmodel;
pub mod villager_esp;
pub mod xcarry;
pub mod zoom;

pub use edge::{Edge, MS_PER_TICK, Phase, delay_ticks, roll};
pub use store::{Store, flush_changed, save, store};
pub use value::Value;

pub(crate) fn eats(bot: &azalea::Client, shared: &crate::session::SharedMutex) -> bool {
    use azalea::entity::inventory::Inventory;
    use azalea_inventory::{ItemStack, components::Consumable};

    if !shared.lock().unwrap().session.use_held {
        return false;
    }
    bot.component::<Inventory>().is_ok_and(|inv| {
        let slot = crate::session::InteractionHand::Main.menu_slot(inv.selected_hotbar_slot);
        matches!(inv.inventory_menu.slot(slot), Some(ItemStack::Present(d)) if d.get_component::<Consumable>().is_some())
    })
}

pub(crate) fn hands_off(st: &crate::session::SharedState) -> bool {
    !st.in_world
        || st.screen_open
        || st.session.dead
        || st.session.gamemode == crate::session::Gamemode::Spectator
}

pub(crate) fn nearest_first(
    centre: (i32, i32),
    chunks: impl IntoIterator<Item = (i32, i32)>,
) -> Vec<(i32, i32)> {
    let mut wanted: Vec<(i32, (i32, i32))> = chunks
        .into_iter()
        .map(|at| {
            let (dx, dz) = (at.0 - centre.0, at.1 - centre.1);
            (dx * dx + dz * dz, at)
        })
        .collect();
    wanted.sort_unstable();
    wanted.into_iter().map(|(_, at)| at).collect()
}

#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub fn builtin_button(ix: registry::ModuleIx, key: &'static str, now: f32) -> ButtonAction {
    if ix == registry::ModuleIx::from(registry::Id::AutoMine) {
        return auto_mine::button(key);
    }
    if ix == registry::ModuleIx::from(registry::Id::OreMiner) {
        return ore_miner::button(key, now);
    }
    if ix == registry::ModuleIx::from(registry::Id::LogoutSpots) {
        logout_spots::button(key);
        return ButtonAction::None;
    }
    if ix == registry::ModuleIx::from(registry::Id::MassTpa) {
        mass_tpa::button(key);
        return ButtonAction::None;
    }
    #[cfg(feature = "seed_cracker")]
    if ix == registry::ModuleIx::from(registry::Id::SeedCracker) {
        seed_cracker::button(key, now);
    }
    #[cfg(not(feature = "seed_cracker"))]
    let _ = (ix, key, now);
    ButtonAction::None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonAction {
    None,
    Close,
}

#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub fn builtin_button_text(
    ix: registry::ModuleIx,
    key: &'static str,
    text: &'static str,
    now: f32,
) -> &'static str {
    #[cfg(feature = "seed_cracker")]
    if ix == registry::ModuleIx::from(registry::Id::SeedCracker) {
        return seed_cracker::button_text(key, text, now);
    }
    if ix == registry::ModuleIx::from(registry::Id::OreMiner) {
        return ore_miner::button_text(key, text, now);
    }
    text
}
