#![cfg_attr(target_arch = "wasm32", feature(alloc_error_hook))]
#![recursion_limit = "256"]

#[cfg(feature = "audio")]
mod audio;
mod blockentities;
mod blocks;
mod client;
mod diag;
#[cfg(any(feature = "eagler", target_arch = "wasm32"))]
mod eagler;

#[cfg(all(
    target_arch = "wasm32",
    feature = "online_mode",
    not(feature = "microsoft_web")
))]
compile_error!(
    "`online_mode` in a wasm32 build needs `microsoft_web` too: a page cannot reach the \
     Microsoft and Mojang sign-in hosts any other way. Add `microsoft_web` to --features, \
     or leave `online_mode` out of the web build."
);

#[cfg(all(feature = "opengl", not(target_os = "android")))]
compile_error!("`opengl` is an Android build option: use it with --features android,opengl.");
mod entities;
#[cfg(feature = "gamepad")]
mod gamepad;
mod generated_items;
mod gui;
mod items;
mod lang;
mod lighting;
#[cfg(feature = "mobile_ui")]
mod mobile;
mod modules;
mod platform;
mod play;
#[cfg(feature = "multiversion")]
mod protocol;
mod renderer;
#[cfg(feature = "replay")]
mod replay;
#[cfg(resource_packs)]
mod resourcepacks;
mod session;
#[cfg(feature = "shader_support")]
mod shaderpack;
#[cfg(singleplayer)]
mod singleplayer;
mod text;
mod util;
#[cfg(voice_chat)]
mod voice_chat;

#[cfg(feature = "alloc_diag")]
#[global_allocator]
static ALLOC: diag::alloc::Counting = diag::alloc::Counting;

#[macro_export]
macro_rules! prof_span {
    ($name:expr) => {
        #[cfg(feature = "profiling")]
        let _prof_span = {
            static PROF_SPAN_ID: ::std::sync::OnceLock<u32> = ::std::sync::OnceLock::new();
            $crate::diag::profiling::span_cached(&PROF_SPAN_ID, $name)
        };
    };
}

use crate::session::SharedMutex;
use azalea_protocol::packets::PROTOCOL_VERSION;
use client::worker::JobQueue;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

pub(crate) static SHARED: OnceLock<Arc<SharedMutex>> = OnceLock::new();
pub(crate) static CHUNK_Q: OnceLock<Arc<JobQueue>> = OnceLock::new();

#[allow(
    dead_code,
    reason = "read only where an asset set can be missing, which is the asset_download builds"
)]
const ASSET_PROBE: &str = "font/default.json";

pub(crate) const ASSET_VERSION: &str = "26.3";

pub(crate) fn assets_root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| match std::env::var_os("MINECRAFT_ASSETS") {
        Some(p) => PathBuf::from(p),
        None => pack_root().join("assets").join("minecraft"),
    })
}

fn pack_root() -> PathBuf {
    #[cfg(feature = "asset_download")]
    {
        client::assets::pack_root(ASSET_VERSION)
    }
    #[cfg(not(feature = "asset_download"))]
    {
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("reference/minecraft-26.3")
    }
}

pub(crate) fn datapack_root() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| match std::env::var_os("MINECRAFT_DATA") {
        Some(p) => PathBuf::from(p),
        None => pack_root().join("data").join("minecraft"),
    })
}

fn assets_present() -> bool {
    #[cfg(feature = "asset_download")]
    {
        platform::assets::read(assets_root().join(ASSET_PROBE)).is_some()
    }
    #[cfg(not(feature = "asset_download"))]
    {
        true
    }
}

pub(crate) fn textures_dir() -> PathBuf {
    match std::env::var_os("MINECRAFT_TEXTURES") {
        Some(p) => PathBuf::from(p),
        None => assets_root().join("textures"),
    }
}

#[cfg(any(
    all(feature = "online_mode", not(target_arch = "wasm32")),
    all(feature = "eagler", not(target_arch = "wasm32")),
    all(explore_modrinth, not(target_arch = "wasm32")),
    all(feature = "asset_download", not(target_arch = "wasm32"))
))]
use rustls as tls;

#[cfg(any(
    all(feature = "online_mode", not(target_arch = "wasm32")),
    all(feature = "eagler", not(target_arch = "wasm32")),
    all(explore_modrinth, not(target_arch = "wasm32")),
    all(feature = "asset_download", not(target_arch = "wasm32"))
))]
pub(crate) fn install_crypto_provider() {
    static INSTALLED: std::sync::Once = std::sync::Once::new();
    INSTALLED.call_once(|| {
        let _ = tls::crypto::ring::default_provider().install_default();
    });
}

#[cfg(all(
    target_os = "android",
    any(feature = "online_mode", feature = "asset_download", feature = "skins")
))]
pub(crate) fn android_tls_config() -> Option<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    match rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
    {
        Ok(builder) => Some(builder.with_root_certificates(roots).with_no_client_auth()),
        Err(e) => {
            log_warn!("net", "no TLS config for Android: {e}");
            None
        }
    }
}

#[cfg(not(any(
    all(feature = "online_mode", not(target_arch = "wasm32")),
    all(feature = "eagler", not(target_arch = "wasm32")),
    all(explore_modrinth, not(target_arch = "wasm32")),
    all(feature = "asset_download", not(target_arch = "wasm32"))
)))]
pub(crate) fn install_crypto_provider() {}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start_web(assets: Vec<u8>, username: String, address: String) -> Result<(), String> {
    console_error_panic_hook::set_once();
    diag::panic_report::install_alloc_error_hook();
    step("start_web entered (build: breadcrumbs)");

    platform::keyboard::install_devtools_passthrough();

    #[cfg(feature = "webgpu")]
    require_webgpu()?;
    #[cfg(not(feature = "webgpu"))]
    claim_webgl2_context()?;

    if assets.is_empty() && cfg!(feature = "asset_download") {
        step("no stored assets; the download screen will ask");
    } else {
        step(&format!("unpacking {} bytes of assets", assets.len()));
        client::mesh_worker::spawn(&assets);
        load_assets(assets)?;
        STORED_ASSETS_LOADED.store(true, std::sync::atomic::Ordering::Relaxed);
    }

    step("assets ready, starting the client");
    start(
        Some(username.trim().to_string()).filter(|u| platform::cli::valid_username(u)),
        Some(address).filter(|a| !a.is_empty()),
    )
    .map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn start_mesh_worker(assets: Vec<u8>) {
    client::mesh_worker::mirror::start(assets);
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn bake_block_lookups() {
    let textures_dir = textures_dir().to_string_lossy().into_owned();
    let textures = renderer::Textures::blocks(&textures_dir);
    let atlas = renderer::build_block_atlas(&textures, &textures_dir, false);
    atlas.tables.publish();
    blocks::install(blocks::Blocks::load(atlas.sprites));
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn take_web_assets() -> Option<Vec<u8>> {
    client::assets::take_installed()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn seed_mod_file(path: String, bytes: Option<Vec<u8>>) {
    #[cfg(lua_mods)]
    platform::packfs::seed(&path, bytes);
    #[cfg(not(lua_mods))]
    let _ = (path, bytes);
}

#[cfg(target_arch = "wasm32")]
static STORED_ASSETS_LOADED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn stored_assets_loaded() -> bool {
    STORED_ASSETS_LOADED.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn ships_assets() -> bool {
    !cfg!(feature = "asset_download")
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn asset_cache_key() -> String {
    let magic = std::str::from_utf8(platform::assets::ARCHIVE_MAGIC).unwrap_or("archive");
    format!("{magic}-{ASSET_VERSION}")
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu")))]
fn claim_webgl2_context() -> Result<(), String> {
    use wasm_bindgen::{JsCast, JsValue};

    let Some(document) = web_sys::window().and_then(|w| w.document()) else {
        return Ok(());
    };
    let Some(canvas) = document
        .get_element_by_id("canvas")
        .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok())
    else {
        return Ok(());
    };
    let options = js_sys::Object::new();
    let set = |name: &str, value: JsValue| {
        let _ = js_sys::Reflect::set(&options, &name.into(), &value);
    };
    set("alpha", JsValue::FALSE);
    set("antialias", JsValue::FALSE);
    set("depth", JsValue::FALSE);
    set("stencil", JsValue::FALSE);
    set("powerPreference", "high-performance".into());
    let (made, reason) = webgl2_attempt(&canvas, Some(&options));
    if made {
        step("WebGL2 context created: opaque, no depth or stencil, high-performance");
        return Ok(());
    }

    let probe = document
        .create_element("canvas")
        .ok()
        .and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok());
    let (probe_made, probe_reason) = match &probe {
        Some(probe) => webgl2_attempt(probe, None),
        None => (false, None),
    };
    if probe_made {
        step("WebGL2 context not created here; wgpu will ask for its own");
        return Ok(());
    }

    let reason = reason.or(probe_reason);
    let mut message = String::from(
        "this browser would not create a WebGL2 context, which the client needs \
         to draw anything. This usually means the computer has no GPU the \
         browser will use, or hardware acceleration is turned off or blocked \
         for this graphics driver. Turn on \"Use graphics acceleration when \
         available\" in the browser's settings and restart it, check what \
         chrome://gpu says about WebGL2, or try another browser.",
    );
    if let Some(reason) = reason {
        message.push_str(&format!(" The browser said: {reason}"));
    }
    Err(message)
}

#[cfg(all(target_arch = "wasm32", not(feature = "webgpu")))]
fn webgl2_attempt(
    canvas: &web_sys::HtmlCanvasElement,
    options: Option<&js_sys::Object>,
) -> (bool, Option<String>) {
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen::{JsCast, JsValue};

    let reason: Rc<RefCell<Option<String>>> = Rc::default();
    let sink = reason.clone();
    let listener = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
        let text = js_sys::Reflect::get(&event, &JsValue::from_str("statusMessage"))
            .ok()
            .and_then(|v| v.as_string())
            .filter(|s| !s.trim().is_empty());
        if text.is_some() {
            *sink.borrow_mut() = text;
        }
    });
    const EVENT: &str = "webglcontextcreationerror";
    let callback = listener.as_ref().unchecked_ref();
    let _ = canvas.add_event_listener_with_callback(EVENT, callback);
    let made = match options {
        Some(options) => canvas.get_context_with_context_options("webgl2", options),
        None => canvas.get_context("webgl2"),
    };
    let _ = canvas.remove_event_listener_with_callback(EVENT, callback);
    drop(listener);
    let reason = reason.borrow_mut().take();
    (matches!(made, Ok(Some(_))), reason)
}

#[cfg(all(target_arch = "wasm32", feature = "webgpu"))]
fn require_webgpu() -> Result<(), String> {
    use wasm_bindgen::JsValue;

    let window = web_sys::window().ok_or_else(|| {
        "no `window`: this build has to run in a browser tab, not a worker".to_string()
    })?;
    let navigator = JsValue::from(window.navigator());
    let gpu = js_sys::Reflect::get(&navigator, &JsValue::from_str("gpu"))
        .map_err(|_| "could not read `navigator.gpu`".to_string())?;
    if gpu.is_undefined() || gpu.is_null() {
        return Err(
            "this browser has no WebGPU (`navigator.gpu` is missing), and this \
                    build has no WebGL2 path compiled into it. Use the WebGL2 site \
                    instead. On a phone, WebGPU needs a recent Chrome or Edge; Firefox \
                    and iOS Safari are still catching up. Serving over https:// or \
                    localhost is also required."
                .to_string(),
        );
    }
    step("navigator.gpu present");
    Ok(())
}

pub fn start(username: Option<String>, address: Option<String>) -> eyre::Result<()> {
    run(platform::cli::Args {
        username,
        address,
        profile: None,
        access_token: None,
    })
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn start_from_cli() -> eyre::Result<()> {
    run(platform::cli::parse())
}

#[cfg(any(target_arch = "wasm32", target_os = "android"))]
pub fn load_assets(packed: Vec<u8>) -> Result<(), String> {
    platform::assets::archive::load(packed)
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: bevy::android::android_activity::AndroidApp) {
    if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| android_run(app))).is_err() {
        platform::logcat::write("android_main panicked, aborting");
        std::process::abort();
    }
}

#[cfg(target_os = "android")]
fn android_run(app: bevy::android::android_activity::AndroidApp) {
    platform::logcat::redirect_stdio();
    step("android_main entered");
    let _ = bevy::android::ANDROID_APP.set(app.clone());
    platform::storage::android_move_to_public();
    platform::logcat::open_file();
    platform::fullscreen::android_init();

    match platform::assets::android::read_apk_archive(&app) {
        Ok(packed) => {
            step(&format!(
                "unpacking {} bytes of bundled assets",
                packed.len()
            ));
            if let Err(e) = load_assets(packed) {
                return step(&format!("assets refused: {e}"));
            }
        }
        Err(_) if cfg!(feature = "asset_download") => {}
        Err(e) => return step(&format!("no assets in the apk: {e}")),
    }

    platform::assets::android::apply_env(&app);

    let (username, address) = platform::assets::android::launch_target(&app);
    step(if address.is_some() {
        "assets ready, starting the client (joining the built-in address)"
    } else {
        "assets ready, starting the client (title screen)"
    });
    if let Err(e) = start(username, address) {
        step(&format!("client exited: {e}"));
    }

    step("event loop ended, finishing the activity");
    finish_and_exit();
}

#[cfg(target_os = "android")]
pub(crate) fn finish_and_exit() -> ! {
    use jni::{jni_sig, jni_str};
    let finished = platform::java::with_activity(|env, activity| {
        env.call_method(activity, jni_str!("finish"), jni_sig!("()V"), &[])
            .map(|_| ())
    });
    match finished {
        Some(Ok(())) => {}
        Some(Err(e)) => step(&format!("Activity.finish failed: {e}")),
        None => step("no AndroidApp to finish"),
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    unsafe extern "C" {
        fn _exit(status: core::ffi::c_int) -> !;
    }
    unsafe { _exit(0) }
}

#[cfg(target_arch = "wasm32")]
pub fn step(message: &str) {
    web_sys::console::log_1(&format!("[mc] {message}").into());
}

#[cfg(target_os = "android")]
pub fn step(message: &str) {
    platform::logcat::write(message);
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
pub fn step(_message: &str) {}

fn authenticate(args: &platform::cli::Args) -> Option<String> {
    #[cfg(all(feature = "online_mode", not(target_arch = "wasm32")))]
    {
        let token = args.access_token.clone()?;
        let name = match client::auth::sign_in_with_token(token) {
            Ok(name) => name,
            Err(message) => {
                eprintln!("{message}");
                std::process::exit(1);
            }
        };
        if let Some(asked) = &args.username
            && !asked.eq_ignore_ascii_case(&name)
        {
            eprintln!(
                "The access token belongs to {name}, but --username asked for {asked}. The token \
                 decides the name; drop --username, or pass the one the token belongs to."
            );
            std::process::exit(2);
        }
        Some(name)
    }
    #[cfg(not(all(feature = "online_mode", not(target_arch = "wasm32"))))]
    {
        let _ = args;
        None
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn create_drop_folders() {
    #[allow(unused_mut)]
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    #[cfg(lua_mods)]
    dirs.push(modules::script::folder());
    #[cfg(lua_mods)]
    dirs.push(platform::storage::dir().join(modules::script::MOD_DATA));
    #[cfg(resource_packs)]
    dirs.push(resourcepacks::dir());
    #[cfg(feature = "shader_support")]
    dirs.push(shaderpack::discover::dir());
    for dir in dirs {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            log_warn!("storage", "could not create {}: {e}", dir.display());
        }
    }
}

fn run(args: platform::cli::Args) -> eyre::Result<()> {
    diag::alloc::label_thread(diag::alloc::Site::Render);
    diag::alloc::init_task_pools();
    diag::panic_report::install_panic_hook();
    #[cfg(not(target_arch = "wasm32"))]
    diag::session_log::start();
    #[cfg(feature = "click_gui")]
    if let Err(e) = modules::profiles::start(args.profile.as_deref()) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            eprintln!("{e}");
            std::process::exit(2);
        }
        #[cfg(target_arch = "wasm32")]
        log_warn!("profile", "{e}");
    }
    client::bot::install_exit_signal_handlers();
    install_crypto_provider();
    let cli_account = authenticate(&args);
    let online = cli_account.is_some();
    let account = cli_account
        .or_else(|| args.username.clone())
        .or_else(gui::accountlist::active_username);
    let needs_account = account.is_none();
    if let Some(name) = account {
        client::bot::set_username(name);
    }
    log_info!(
        "net",
        "Torch Client ({} mode), protocol {PROTOCOL_VERSION} (MC {})",
        if online { "online" } else { "offline" },
        azalea_protocol::packets::VERSION_NAME
    );
    if needs_account {
        log_info!("net", "no account yet: opening the account screen");
    }

    #[cfg(not(target_arch = "wasm32"))]
    create_drop_folders();

    {
        let threads = std::env::var("MC_POOL_THREADS")
            .ok()
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(4);
        bevy::tasks::ComputeTaskPool::get_or_init(|| {
            bevy::tasks::TaskPoolBuilder::new()
                .num_threads(threads)
                .thread_name("Compute Task Pool".to_string())
                .build()
        });
        log_info!("net", "compute pool: {threads} threads");
    }

    #[cfg(feature = "asset_download")]
    {
        let started = platform::time::Instant::now();
        if client::assets::mount() {
            log_info!(
                "assets",
                "mounted the installed set in {:.0} ms",
                started.elapsed().as_secs_f32() * 1000.0
            );
        }
    }
    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    audio::init_from_archive();

    let assets_root = assets_root();
    log_info!("assets", "root {}", assets_root.display());

    let have_assets = assets_present();
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    if have_assets {
        client::update_checker::spawn();
    }
    #[cfg(resource_packs)]
    if have_assets {
        resourcepacks::mount();
        #[cfg(feature = "audio")]
        audio::packs_changed();
    }
    #[cfg(lua_mods)]
    if have_assets {
        modules::script::init();
    }
    let (atlas_image, gui_atlas) = if have_assets {
        step("building the atlases");
        let (block, gui) = renderer::reload::build_atlases().install();
        (block, Arc::new(gui))
    } else {
        log_info!("assets", "no asset set found; opening the download screen");
        (
            renderer::placeholder_atlas(),
            Arc::new(gui::atlas::GuiAtlas::boot()),
        )
    };

    let address = args.address;

    let shared = Arc::new(SharedMutex::default());
    SHARED.set(shared.clone()).ok();
    #[cfg(feature = "click_gui")]
    modules::profiles::warn_read_only(&shared);
    CHUNK_Q
        .set(client::worker::spawn_chunk_workers(shared.clone()))
        .ok();
    client::worldsync::start_light_thread();
    client::worldsync::install_block_change_hook();
    azalea_world::chunk::set_decode_failure_hook(client::worldsync::chunk_decode_failed);
    gui::tooltip::install_chat_lookup();
    #[cfg(feature = "render_lod")]
    client::chunk_cache::install();
    #[cfg(feature = "click_gui")]
    crate::modules::fake_player::install();
    #[cfg(feature = "replay")]
    crate::replay::install();
    let tracing = crate::diag::trace_enabled();
    if tracing
        && azalea_protocol::packet_trace::set_sent_packet_hook(Box::new(move |p| {
            if tracing && let Some(name) = p.name {
                crate::diag::note_sent_packet(name);
            }
        }))
        .is_err()
    {
        log_warn!(
            "net",
            "the serverbound packet trace could not be installed because something else              already owns the hook; the opening trace will show only what the server sends."
        );
    }

    diag::start_watchdog();

    let startup = if !have_assets {
        #[cfg(feature = "asset_download")]
        {
            gui::render::StartupState {
                screen: gui::Screen::AssetDownload,
                first_run: true,
                pending_connect: address,
                after_download: if needs_account {
                    gui::profile::entry_screen()
                } else {
                    gui::Screen::Title
                },
            }
        }
        #[cfg(not(feature = "asset_download"))]
        {
            unreachable!()
        }
    } else if needs_account {
        gui::render::StartupState {
            screen: gui::profile::entry_screen(),
            first_run: true,
            pending_connect: address,
            ..Default::default()
        }
    } else {
        gui::render::StartupState {
            screen: match address {
                Some(address) => match client::bot::start_bot(address) {
                    Ok(()) => gui::Screen::LevelLoading,
                    Err(_) => gui::Screen::Title,
                },
                None => gui::Screen::Title,
            },
            ..Default::default()
        }
    };

    step("handing off to the renderer");
    renderer::run(shared, atlas_image, gui_atlas, startup, have_assets);
    Ok(())
}
