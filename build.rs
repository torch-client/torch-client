#[path = "build/lang.rs"]
mod lang;

fn main() {
    lang::run();

    println!("cargo::rustc-check-cfg=cfg(packed_assets)");

    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if arch == "wasm32" || os == "android" {
        println!("cargo::rustc-cfg=packed_assets");
    }

    println!("cargo::rustc-check-cfg=cfg(resource_packs)");
    println!("cargo::rustc-check-cfg=cfg(explore_modrinth)");
    println!("cargo::rustc-check-cfg=cfg(cem)");
    if std::env::var_os("CARGO_FEATURE_RESOURCEPACKS").is_some() {
        println!("cargo::rustc-cfg=resource_packs");
        if std::env::var_os("CARGO_FEATURE_EXPLORE_MODRINTH").is_some() {
            println!("cargo::rustc-cfg=explore_modrinth");
        }
        if std::env::var_os("CARGO_FEATURE_CEM").is_some() {
            println!("cargo::rustc-cfg=cem");
        }
    }

    println!("cargo::rustc-check-cfg=cfg(lua_mods)");
    if std::env::var_os("CARGO_FEATURE_LUA_MODS").is_some() {
        println!("cargo::rustc-cfg=lua_mods");
    }

    println!("cargo::rustc-check-cfg=cfg(voice_chat)");
    if std::env::var_os("CARGO_FEATURE_VOICE_CHAT").is_some() && arch != "wasm32" && os != "android"
    {
        println!("cargo::rustc-cfg=voice_chat");
    }

    println!("cargo::rustc-check-cfg=cfg(singleplayer)");
    if std::env::var_os("CARGO_FEATURE_SINGLEPLAYER").is_some() {
        println!("cargo::rustc-cfg=singleplayer");
    }

    println!("cargo::rustc-check-cfg=cfg(seed_lod)");
    if std::env::var_os("CARGO_FEATURE_RENDER_LOD").is_some()
        && std::env::var_os("CARGO_FEATURE_SINGLEPLAYER").is_some()
    {
        println!("cargo::rustc-cfg=seed_lod");
    }

    println!("cargo::rustc-check-cfg=cfg(self_update)");
    if std::env::var_os("CARGO_FEATURE_SELF_UPDATE").is_some()
        && (os == "linux" || os == "windows")
        && arch == "x86_64"
    {
        println!("cargo::rustc-cfg=self_update");
    }

    println!("cargo::rustc-check-cfg=cfg(eagler_skins)");
    if std::env::var_os("CARGO_FEATURE_SKINS").is_some()
        && (std::env::var_os("CARGO_FEATURE_EAGLER").is_some() || arch == "wasm32")
    {
        println!("cargo::rustc-cfg=eagler_skins");
    }

    println!("cargo::rustc-check-cfg=cfg(gl_backend)");
    if (arch == "wasm32" && std::env::var_os("CARGO_FEATURE_WEBGPU").is_none())
        || std::env::var_os("CARGO_FEATURE_OPENGL").is_some()
    {
        println!("cargo::rustc-cfg=gl_backend");
    }

    if os == "windows" {
        winresource::WindowsResource::new()
            .set_icon("windows/icon.ico")
            .compile()
            .expect("embedding windows/icon.ico");
    }

    println!("cargo::rustc-check-cfg=cfg(fight_log)");
    if std::env::var_os("CARGO_FEATURE_CLICK_GUI").is_some() && arch != "wasm32" && os != "android"
    {
        println!("cargo::rustc-cfg=fight_log");
    }
}
