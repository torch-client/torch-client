pub(crate) mod address;
pub(crate) mod assets;
pub(crate) mod cli;
pub(crate) mod clipboard;
#[cfg(all(feature = "mobile_ui", target_os = "android"))]
pub(crate) mod device;
#[cfg(target_arch = "wasm32")]
pub(crate) mod download;
#[cfg(all(target_os = "android", singleplayer))]
#[path = "download_android.rs"]
pub(crate) mod download;
pub(crate) mod env;
pub(crate) mod executor;
pub(crate) mod fullscreen;
#[cfg(target_os = "android")]
pub(crate) mod gamefiles;
#[cfg(all(feature = "mobile_ui", target_os = "android"))]
pub(crate) mod gyro;
#[cfg(any(
    target_arch = "wasm32",
    feature = "asset_download",
    feature = "skins",
    feature = "update_checker",
    resource_packs,
    lua_mods
))]
pub(crate) mod http;
#[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
pub(crate) mod icon;
#[cfg(target_os = "android")]
pub(crate) mod java;
pub(crate) mod keyboard;
#[cfg(feature = "multi_language")]
pub(crate) mod locale;
#[cfg(target_os = "android")]
pub(crate) mod logcat;
pub(crate) mod notify;
pub(crate) mod orientation;
#[cfg(any(
    feature = "shader_support",
    resource_packs,
    lua_mods,
    all(target_arch = "wasm32", any(eagler_skins, feature = "asset_download"))
))]
pub(crate) mod packfs;
#[cfg(target_os = "android")]
pub(crate) mod perf_hint;
pub(crate) mod pointer;
#[cfg(all(target_arch = "wasm32", feature = "screen_record"))]
pub(crate) mod record;
pub(crate) mod screenshot;
pub(crate) mod storage;
#[cfg(any(test, target_os = "android"))]
mod text_mirror;
pub(crate) mod time;
#[cfg(all(
    target_arch = "wasm32",
    any(
        feature = "shader_support",
        resource_packs,
        eagler_skins,
        lua_mods,
        feature = "asset_download",
        feature = "replay"
    )
))]
pub(crate) mod upload;
#[cfg(all(target_os = "android", any(resource_packs, singleplayer)))]
#[path = "upload_android.rs"]
pub(crate) mod upload;
pub(crate) mod url;

#[cfg(target_arch = "wasm32")]
pub(crate) fn describe_js(value: &wasm_bindgen::JsValue) -> String {
    value
        .as_string()
        .or_else(|| {
            js_sys::Reflect::get(value, &"message".into())
                .ok()?
                .as_string()
        })
        .unwrap_or_else(|| format!("{value:?}"))
}
