pub(crate) mod backed;
pub(crate) mod backend;
pub(crate) mod gamerules;
#[cfg(target_arch = "wasm32")]
pub(crate) mod install;
#[cfg(target_arch = "wasm32")]
mod js;
#[cfg_attr(target_arch = "wasm32", path = "library_web.rs")]
mod library;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod locate;
mod pipe;
pub(crate) mod store;
pub(crate) mod worldgen_data;

pub(crate) const VERSION: &str = "26.3";

pub(crate) use library::ready as library_ready;
