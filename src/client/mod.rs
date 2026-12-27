#[cfg(feature = "asset_download")]
pub(crate) mod advancements;
pub(crate) mod assets;
#[cfg(feature = "online_mode")]
pub(crate) mod auth;
#[cfg(feature = "online_mode")]
pub(crate) mod ban;
#[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
pub(crate) mod bedrock_art;
pub(crate) mod block_tags;
pub(crate) mod bossbar;
pub(crate) mod bot;
pub(crate) mod brand;
pub(crate) mod chat_recv;
pub(crate) mod chat_sign;
pub(crate) mod chat_text;
#[cfg(target_arch = "wasm32")]
pub(crate) mod chat_trace;
#[cfg(feature = "render_lod")]
pub(crate) mod chunk_cache;
pub(crate) mod cooldowns;
pub(crate) mod dialogs;
pub(crate) mod envprobe;
pub(crate) mod hotbar_pop;
#[cfg(feature = "asset_download")]
pub(crate) mod language;
pub(crate) mod level_load;
#[cfg(feature = "render_lod")]
pub(crate) mod lod_cache;
#[cfg(all(feature = "render_lod", not(target_arch = "wasm32")))]
pub(crate) mod lod_disk;
pub(crate) mod mesh_worker;
pub(crate) mod outbox;
pub(crate) mod packets;
#[cfg(any(
    feature = "eagler",
    target_arch = "wasm32",
    singleplayer,
    feature = "replay"
))]
pub(crate) mod parked;
#[cfg(all(resource_packs, feature = "asset_download"))]
pub(crate) mod programmer_art;
pub(crate) mod recipes;
#[cfg(any(self_update, all(singleplayer, target_arch = "wasm32")))]
pub(crate) mod release;
#[cfg(self_update)]
pub(crate) mod self_update;
pub(crate) mod server_packs;
pub(crate) mod server_screens;
#[cfg(feature = "audio")]
pub(crate) mod server_sounds;
#[cfg(feature = "skins")]
pub(crate) mod skins;
pub(crate) mod sky_flash;
pub(crate) mod stats;
pub(crate) mod sulfur_archetypes;
pub(crate) mod tablist;
pub(crate) mod tick;
pub(crate) mod tick_rate;
pub(crate) mod tps;
pub(crate) mod tracking;
#[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
pub(crate) mod update_checker;
pub(crate) mod viewwindow;
pub(crate) mod worker;
#[cfg(seed_lod)]
pub(crate) mod world_seed;
pub(crate) mod worldsync;
