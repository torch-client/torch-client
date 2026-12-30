pub(crate) mod adventure;
pub(crate) mod area_cloud;
pub(crate) mod arrow_particles;
pub(crate) mod commands;
pub(crate) mod dialog;
pub(crate) mod effect_particles;
pub(crate) mod elytra;
pub(crate) mod emit;
pub(crate) mod entity_collect;
#[cfg(feature = "audio")]
pub(crate) mod entity_sounds;
pub(crate) mod event_particles;
pub(crate) mod flight;
pub(crate) mod geyser;
pub(crate) mod interaction;
pub(crate) mod inventory_bridge;
#[cfg(feature = "click_gui")]
pub(crate) mod item_components;
pub(crate) mod item_pickup;
pub(crate) mod item_use;
mod mannequin_skin;
pub(crate) mod mob_effects;
pub(crate) mod module_hooks;
pub(crate) mod pick_box;
pub(crate) mod piston_push;
pub(crate) mod placement;
#[cfg(feature = "audio")]
pub(crate) mod player_sounds;
pub(crate) mod powder_snow;
pub(crate) mod push;
pub(crate) mod redstone;
pub(crate) mod registry_ids;
pub(crate) mod render_range;
pub(crate) mod riding;
pub(crate) mod riptide;
pub(crate) mod rockets;
pub(crate) mod saved_hotbars;
pub(crate) mod spear;
pub(crate) mod totem;
pub(crate) mod tracking_emitter;

pub(crate) fn move_flags(
    physics: &azalea::entity::Physics,
    on_ground: bool,
) -> azalea_protocol::common::movements::MoveFlags {
    azalea_protocol::common::movements::MoveFlags {
        on_ground,
        horizontal_collision: physics.horizontal_collision,
    }
}
