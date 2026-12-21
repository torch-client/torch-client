#[cfg(not(target_arch = "wasm32"))]
pub(crate) use super::library::Locator;
#[cfg(all(seed_lod, not(target_arch = "wasm32")))]
pub(crate) use super::library::Surface;
#[cfg(target_arch = "wasm32")]
pub(crate) use super::query_web::Locator;
#[cfg(all(seed_lod, target_arch = "wasm32"))]
pub(crate) use super::query_web::Surface;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct TwLocateResult {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub chunks_checked: u32,
}

#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub(crate) const TW_LOCATE_PENDING: i32 = 0;
#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub(crate) const TW_LOCATE_FOUND: i32 = 1;
#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub(crate) const TW_LOCATE_NOT_FOUND: i32 = 2;

#[cfg(seed_lod)]
#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct TwSurfacePoint {
    pub height: i16,
    pub biome: u16,
}

#[cfg(seed_lod)]
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct TwSurfaceTile {
    pub x: i32,
    pub z: i32,
    pub step: u32,
    pub size: u32,
}

#[cfg_attr(not(any(feature = "click_gui", seed_lod)), allow(dead_code))]
pub(crate) fn available() -> bool {
    #[cfg(target_arch = "wasm32")]
    if !crate::client::mesh_worker::page_url("torchWorldSingle", "").is_empty() {
        return false;
    }
    super::library_ready()
}

#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub(crate) fn open(seed: i64) -> Result<Locator, String> {
    let data = super::backend::data(true)?;
    let options = serde_json::json!({
        "seed": seed.to_string(),
        "worldgen_data": data.worldgen.to_string_lossy(),
        "structure_data": data.structure.to_string_lossy(),
    })
    .to_string();
    #[cfg(not(target_arch = "wasm32"))]
    return Locator::new(&options);
    #[cfg(target_arch = "wasm32")]
    Locator::new(&options, data.packed)
}

#[cfg(seed_lod)]
pub(crate) fn open_surface(seed: i64) -> Result<Surface, String> {
    let data = super::backend::data(false)?;
    #[cfg(not(target_arch = "wasm32"))]
    let threads = std::thread::available_parallelism().map_or(1, |n| (n.get() / 4).clamp(1, 4));
    #[cfg(target_arch = "wasm32")]
    let threads = 2;
    let options = serde_json::json!({
        "seed": seed.to_string(),
        "worldgen_data": data.worldgen.to_string_lossy(),
        "threads": threads,
    })
    .to_string();
    #[cfg(not(target_arch = "wasm32"))]
    return Surface::new(&options);
    #[cfg(target_arch = "wasm32")]
    Surface::new(&options, data.packed)
}
