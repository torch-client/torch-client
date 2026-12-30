use std::path::PathBuf;
#[cfg(all(feature = "audio", target_arch = "wasm32"))]
use std::sync::atomic::AtomicU32;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

#[cfg(feature = "audio")]
use crate::audio::subset::Set;
use crate::lang::Key;
use crate::util::hash::sha1_hex;
use crate::util::zip;
use crate::{log_info, log_warn};

pub(super) const VERSION_MANIFEST: &str =
    "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";

const OBJECT_STORE: &str = "https://resources.download.minecraft.net";

#[cfg(target_arch = "wasm32")]
const OBJECT_PROXY: &str = "https://getstuff.xpncvr.workers.dev/";

const NAMESPACE_DIR: &str = "assets/minecraft/";

const DATA_DIR: &str = "data/minecraft/";

const ASSET_KEY_PREFIX: &str = NAMESPACE_DIR;

pub(super) const NAMESPACE_PREFIX: &str = "minecraft/";

const PANORAMA_DIR: &str = "textures/gui/title/background/";

const UNIFONT_JSON_KEY: &str = "font/include/unifont.json";
const UNIFONT_ZIP_KEY: &str = "font/unifont.zip";

const PACK_ICON_SOURCE: &str = "pack.png";
const PACK_ICON_KEY: &str = "assets/minecraft/textures/gui/pack.png";

const META_KEY: &str = ".meta";

#[cfg(feature = "asset_download")]
const LANGUAGES_KEY: &str = ".languages";

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub(crate) mod transfer;

#[derive(Default)]
struct Kept {
    entries: Vec<(String, Vec<u8>)>,
    objects: u8,
    #[cfg_attr(not(feature = "asset_download"), allow(dead_code))]
    languages: bool,
}

impl Kept {
    fn current() -> Kept {
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        return transfer::kept();
        #[cfg(not(all(target_arch = "wasm32", feature = "asset_download")))]
        Kept::default()
    }
}

#[derive(Default)]
struct Collected {
    base: Vec<(String, Vec<u8>)>,
    singleplayer: Vec<(String, Vec<u8>)>,
}

fn fold(entries: &mut Vec<(String, Vec<u8>)>, add: impl IntoIterator<Item = (String, Vec<u8>)>) {
    for (key, bytes) in add {
        match entries.iter().position(|(k, _)| *k == key) {
            Some(at) => entries[at].1 = bytes,
            None => entries.push((key, bytes)),
        }
    }
}

const KEEP_LIST: &str = include_str!("../../tools/asset_keep_list.txt");

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn root() -> PathBuf {
    match std::env::var_os("MC_ASSET_DIR") {
        Some(p) => PathBuf::from(p),
        None => default_root(),
    }
}

#[cfg(all(
    not(target_arch = "wasm32"),
    not(target_os = "windows"),
    not(target_os = "android")
))]
fn default_root() -> PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(cache) = crate::platform::storage::xdg_cache_home() {
        return cache.join("torch-client/assets");
    }
    #[cfg(target_os = "macos")]
    if let Some(cache) = crate::platform::storage::macos_library("Caches") {
        return cache.join("torch-client/assets");
    }
    std::env::temp_dir().join("torch-client/assets")
}

#[cfg(target_os = "android")]
fn default_root() -> PathBuf {
    crate::platform::storage::dir().join("assets")
}

#[cfg(all(not(target_arch = "wasm32"), target_os = "windows"))]
fn default_root() -> PathBuf {
    use crate::platform::storage::WINDOWS_FOLDER as FOLDER;

    match std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()) {
        Some(local) => PathBuf::from(local).join(FOLDER).join("assets"),
        None => std::env::temp_dir().join(FOLDER).join("assets"),
    }
}

pub(crate) fn pack_root(version: &str) -> PathBuf {
    #[cfg(target_arch = "wasm32")]
    {
        PathBuf::from("/assets").join(version)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        root().join("versions").join(version)
    }
}

mod store {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) use native::*;
    #[cfg(target_arch = "wasm32")]
    pub(super) use web::*;

    #[cfg(not(target_arch = "wasm32"))]
    mod native {
        use std::path::PathBuf;

        fn version_pack(version: &str) -> PathBuf {
            super::super::root()
                .join("versions")
                .join(format!("{version}.bin"))
        }

        fn index_pack(id: &str) -> PathBuf {
            super::super::root()
                .join("indexes")
                .join(format!("{id}.bin"))
        }

        fn save(path: PathBuf, bytes: &[u8]) -> Result<(), String> {
            super::super::write_whole(&path, bytes)?;
            crate::log_info!("assets", "wrote {} ({} bytes)", path.display(), bytes.len());
            Ok(())
        }

        pub(in crate::client::assets) fn save_version(
            version: &str,
            bytes: &[u8],
        ) -> Result<(), String> {
            save(version_pack(version), bytes)
        }

        pub(in crate::client::assets) fn save_index(id: &str, bytes: &[u8]) -> Result<(), String> {
            save(index_pack(id), bytes)
        }

        pub(in crate::client::assets) fn index_keys(
            id: &str,
        ) -> Option<std::collections::HashSet<String>> {
            let path = index_pack(id);
            let len = std::fs::metadata(&path).ok()?.len();
            let mut file = std::io::BufReader::new(std::fs::File::open(&path).ok()?);
            let (table, blobs_at) = crate::platform::assets::read_table(&mut file).ok()?;
            let blobs: u64 = table.iter().map(|(_, n)| u64::from(*n)).sum();
            (blobs_at + blobs == len).then(|| table.into_iter().map(|(key, _)| key).collect())
        }

        pub(in crate::client::assets) fn load_version(version: &str) -> Option<Vec<u8>> {
            std::fs::read(version_pack(version)).ok()
        }

        pub(in crate::client::assets) fn load_index(id: &str) -> Option<Vec<u8>> {
            std::fs::read(index_pack(id)).ok()
        }
    }

    #[cfg(target_arch = "wasm32")]
    mod web {
        use std::sync::Mutex;

        pub(in crate::client::assets) struct Installed {
            pub(in crate::client::assets) bytes: Vec<u8>,
            pub(in crate::client::assets) taken: bool,
            pub(in crate::client::assets) mounted: bool,
        }

        pub(in crate::client::assets) static INSTALLED: Mutex<Option<Installed>> = Mutex::new(None);

        pub(in crate::client::assets) fn save_version(
            _version: &str,
            bytes: &[u8],
        ) -> Result<(), String> {
            *INSTALLED.lock().unwrap() = Some(Installed {
                bytes: bytes.to_vec(),
                taken: false,
                mounted: false,
            });
            crate::log_info!("assets", "archive built, {} bytes", bytes.len());
            Ok(())
        }

        pub(in crate::client::assets) fn index_keys(
            _id: &str,
        ) -> Option<std::collections::HashSet<String>> {
            None
        }

        pub(in crate::client::assets) fn load_version(_version: &str) -> Option<Vec<u8>> {
            INSTALLED
                .lock()
                .unwrap()
                .as_ref()
                .map(|installed| installed.bytes.clone())
        }

        pub(in crate::client::assets) fn load_index(_id: &str) -> Option<Vec<u8>> {
            None
        }
    }
}

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub(crate) fn clear_web_cache() -> Result<(), String> {
    call_page("clearStoredAssets")?;
    crate::log_debug!("assets", "asked the page to clear the stored archive");
    Ok(())
}

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
fn call_page(name: &str) -> Result<(), String> {
    use wasm_bindgen::{JsCast, JsValue};

    let window = web_sys::window().ok_or_else(|| "no window".to_owned())?;
    let f = js_sys::Reflect::get(&window, &JsValue::from_str(name))
        .map_err(|_| format!("the page defines no {name}"))?;
    let f = f
        .dyn_ref::<js_sys::Function>()
        .ok_or_else(|| format!("{name} is not a function"))?;
    f.call0(&window).map_err(|_| format!("{name} threw"))?;
    Ok(())
}

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub(crate) fn keep_and_reload() {
    if let Err(e) = call_page("keepStoredAssetsAndReload") {
        log_warn!("assets", "{e}; not reloading");
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn take_installed() -> Option<Vec<u8>> {
    let mut slot = store::INSTALLED.lock().unwrap();
    let installed = slot.as_mut()?;
    installed.taken = true;
    if installed.mounted {
        return slot.take().map(|installed| installed.bytes);
    }
    Some(installed.bytes.clone())
}

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub(crate) fn installed_mounted(read: impl FnOnce(&[u8])) {
    let mut slot = store::INSTALLED.lock().unwrap();
    let Some(installed) = slot.as_mut() else {
        return;
    };
    read(&installed.bytes);
    installed.mounted = true;
    if installed.taken {
        *slot = None;
    }
}

pub(crate) fn mount() -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        MISSING.store(0, Ordering::Relaxed);
        finish_pending_clear();
    }

    #[cfg(not(target_arch = "wasm32"))]
    if std::env::var_os("MINECRAFT_ASSETS").is_some() {
        return false;
    }

    let version = crate::ASSET_VERSION;
    let Some(bytes) = store::load_version(version) else {
        return false;
    };
    let jar_layer = match crate::platform::assets::unpack(bytes) {
        Ok(layer) => layer,
        Err(e) => {
            log_warn!("assets", "the {version} archive is not readable: {e}");
            return false;
        }
    };

    let meta: serde_json::Value = jar_layer
        .get(META_KEY)
        .and_then(|b| serde_json::from_slice(b).ok())
        .unwrap_or(serde_json::Value::Null);
    let recorded = meta["version"].as_str().unwrap_or("");
    if recorded != version {
        log_warn!(
            "assets",
            "the archive holds {recorded:?}, not {version}; ignoring it"
        );
        return false;
    }

    #[cfg(feature = "asset_download")]
    match jar_layer.get(LANGUAGES_KEY) {
        Some(table) => super::language::adopt(table),
        None => log_info!("assets", "the {version} archive lists no languages"),
    }

    let index = meta["index"].as_str();

    #[cfg(not(target_arch = "wasm32"))]
    {
        #[cfg(feature = "audio")]
        if crate::platform::storage::SOUNDS_SKIPPED
            .load()
            .is_some_and(|s| !s.trim().is_empty())
        {
            SOUNDS_SKIPPED.store(true, Ordering::Relaxed);
        }
        let wanted = wanted_objects(|key| jar_layer.get(key).copied());
        WANTED.store(wanted, Ordering::Relaxed);
        *MOUNTED_INDEX.lock().unwrap() = index.map(str::to_owned);
        let missing = (wanted | wanted_sounds()) & !present(index);
        MISSING.store(missing, Ordering::Relaxed);

        if missing & piece::SOUNDS != 0 {
            log_info!(
                "assets",
                "audio is enabled but no sound set is installed; the download screen will fetch it"
            );
            return false;
        }
        if missing & piece::OBJECTS != 0 {
            log_warn!(
                "assets",
                "the objects layer lacks pieces this build wants ({missing:#b}); \
                 Manage Storage can fetch them"
            );
        }
    }

    let mut layers = Vec::with_capacity(2);
    if let Some(id) = index {
        match store::load_index(id)
            .ok_or_else(|| "not on disk".to_owned())
            .and_then(crate::platform::assets::unpack)
        {
            Ok(layer) => {
                log_info!("assets", "objects layer {id}: {} entries", layer.len());
                layers.push(layer);
            }
            Err(e) => {
                log_warn!("assets", "objects layer {id} unreadable: {e}");
                #[cfg(not(target_arch = "wasm32"))]
                MISSING.fetch_or(WANTED.load(Ordering::Relaxed), Ordering::Relaxed);
            }
        }
        #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
        crate::audio::init(id);
    }
    log_info!("assets", "jar layer {version}: {} entries", jar_layer.len());
    layers.push(jar_layer);

    if let Err(e) = crate::platform::assets::archive::install(layers) {
        log_warn!("assets", "could not mount the assets: {e}");
        return false;
    }
    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    crate::audio::init_from_archive();
    #[cfg(not(target_arch = "wasm32"))]
    RESTART_PENDING.store(false, Ordering::Relaxed);
    true
}

mod piece {
    pub(super) const PANORAMA: u8 = 1;
    pub(super) const UNIFONT: u8 = 2;
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) const SOUNDS: u8 = 4;
    pub(super) const SINGLEPLAYER: u8 = 8;
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub(super) const OBJECTS: u8 = PANORAMA | UNIFONT;
}

fn wanted_objects<'a>(get: impl Fn(&str) -> Option<&'a [u8]>) -> u8 {
    let mut wanted = 0;
    if panorama_is_stubbed(&get) {
        wanted |= piece::PANORAMA;
    }
    if cfg!(feature = "full_font") && unifont_is_stubbed(&get) {
        wanted |= piece::UNIFONT;
    }
    wanted
}

#[cfg(not(target_arch = "wasm32"))]
fn wanted_sounds() -> u8 {
    #[cfg(feature = "audio")]
    if !SOUNDS_SKIPPED.load(Ordering::Relaxed) {
        return piece::SOUNDS;
    }
    0
}

#[cfg(not(target_arch = "wasm32"))]
fn present(index: Option<&str>) -> u8 {
    let Some(id) = index else {
        return 0;
    };
    #[cfg_attr(not(feature = "audio"), allow(unused_mut))]
    let mut held = store::index_keys(id).map_or(0, |keys| objects_hold(|key| keys.contains(key)));
    #[cfg(feature = "audio")]
    if crate::audio::store::installed(id) {
        held |= piece::SOUNDS;
    }
    held
}

fn objects_hold(has: impl Fn(&str) -> bool) -> u8 {
    let mut held = 0;
    if (0..6).all(|face| has(&panorama_face(face))) {
        held |= piece::PANORAMA;
    }
    if has(&format!("{ASSET_KEY_PREFIX}{UNIFONT_JSON_KEY}"))
        && has(&format!("{ASSET_KEY_PREFIX}{UNIFONT_ZIP_KEY}"))
    {
        held |= piece::UNIFONT;
    }
    held
}

fn object_wanted(want: u8, key: &str) -> bool {
    (want & piece::PANORAMA != 0 && key.starts_with(PANORAMA_DIR))
        || (want & piece::UNIFONT != 0 && (key == UNIFONT_JSON_KEY || key == UNIFONT_ZIP_KEY))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_whole(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;

    let parent = path.parent();
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("could not create the folder {}: {e}", parent.display()))?;
    }
    let part = path.with_extension("part");
    let written = std::fs::File::create(&part)
        .map_err(|e| format!("could not create {}: {e}", part.display()))
        .and_then(|mut file| {
            file.write_all(bytes)
                .and_then(|()| file.sync_all())
                .map_err(|e| {
                    format!(
                        "could not write {} bytes to {}: {e}",
                        bytes.len(),
                        part.display()
                    )
                })
        })
        .and_then(|()| {
            rename_retrying(&part, path).map_err(|e| {
                format!(
                    "could not rename {} to {}: {e}",
                    part.display(),
                    path.display()
                )
            })
        });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    #[cfg(unix)]
    if let Some(dir) = parent.and_then(|p| std::fs::File::open(p).ok()) {
        let _ = dir.sync_all();
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn rename_retrying(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    #[cfg(windows)]
    for _ in 0..50 {
        match std::fs::rename(from, to) {
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            other => return other,
        }
    }
    std::fs::rename(from, to)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clear_native_cache() -> Result<(), String> {
    let result = delete_sets();
    #[cfg(singleplayer)]
    if let Err(e) = crate::singleplayer::worldgen_data::clear() {
        log_warn!("assets", "could not delete the singleplayer data: {e}");
    }
    if result.is_err() {
        let marker = root().join(CLEAR_MARKER);
        if let Err(e) = std::fs::write(&marker, b"") {
            log_warn!("assets", "could not leave {}: {e}", marker.display());
        }
    }
    result
}

#[cfg(not(target_arch = "wasm32"))]
const CLEAR_MARKER: &str = ".clear-pending";

#[cfg(not(target_arch = "wasm32"))]
fn finish_pending_clear() {
    let marker = root().join(CLEAR_MARKER);
    if !marker.is_file() {
        return;
    }
    log_info!("assets", "finishing the clear the last session started");
    match delete_sets() {
        Ok(()) => {
            let _ = std::fs::remove_file(&marker);
        }
        Err(e) => log_warn!("assets", "the clear is still not finished: {e}"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn delete_sets() -> Result<(), String> {
    let mut removed = 0usize;
    let mut first_failure = None;
    for dir in ["versions", "indexes", "sounds"] {
        let Ok(entries) = std::fs::read_dir(root().join(dir)) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            let ours = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| matches!(e, "bin" | "json" | "part"));
            if !ours || !path.is_file() {
                continue;
            }
            match std::fs::remove_file(&path) {
                Ok(()) => removed += 1,
                Err(e) => {
                    log_warn!("assets", "could not delete {}: {e}", path.display());
                    first_failure.get_or_insert_with(|| format!("{}: {e}", path.display()));
                }
            }
        }
    }
    log_info!(
        "assets",
        "cleared {removed} files under {}",
        root().display()
    );
    first_failure.map_or(Ok(()), Err)
}

fn jar_key(name: &str) -> Option<String> {
    let inside = name.starts_with(NAMESPACE_DIR) || name.starts_with(DATA_DIR);
    inside.then(|| name.to_owned())
}

const REPORT_STEP: u64 = 4 * 1024 * 1024;

fn progress_line(done: u64, total: u64) -> String {
    use crate::util::bytes::Bytes;
    if total == 0 {
        return Bytes(done).to_string();
    }
    format!(
        "{} of {} ({}%)",
        Bytes(done),
        Bytes(total),
        done * 100 / total
    )
}

fn object_url(hash: &str) -> String {
    let direct = format!("{OBJECT_STORE}/{}/{hash}", &hash[..2]);
    #[cfg(target_arch = "wasm32")]
    {
        format!("{OBJECT_PROXY}{direct}")
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        direct
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Part {
    Base,
    Singleplayer,
}

impl Part {
    fn named(heading: &str) -> Option<Part> {
        match heading {
            "singleplayer" => Some(Part::Singleplayer),
            _ => None,
        }
    }
}

fn part(key: &str) -> Option<Part> {
    let mut current = Some(Part::Base);
    for line in KEEP_LIST.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(heading) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            current = Part::named(heading);
            continue;
        }
        let matched = match line.strip_suffix('/') {
            Some(dir) => key.starts_with(dir) && key.as_bytes().get(dir.len()) == Some(&b'/'),
            None => key == line,
        };
        if matched && current.is_some() {
            return current;
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Stage {
    Idle,
    Asking,
    Downloading,
    Extracting,
    Fetching,
    Sounds,
    Done,
    Cancelled,
    Failed,
}

impl Stage {
    fn code(self) -> u8 {
        match self {
            Stage::Idle => 0,
            Stage::Asking => 1,
            Stage::Downloading => 2,
            Stage::Extracting => 3,
            Stage::Fetching => 4,
            Stage::Done => 5,
            Stage::Cancelled => 6,
            Stage::Failed => 7,
            Stage::Sounds => 8,
        }
    }

    fn from_code(c: u8) -> Stage {
        match c {
            1 => Stage::Asking,
            2 => Stage::Downloading,
            3 => Stage::Extracting,
            4 => Stage::Fetching,
            5 => Stage::Done,
            6 => Stage::Cancelled,
            7 => Stage::Failed,
            8 => Stage::Sounds,
            _ => Stage::Idle,
        }
    }
}

pub(crate) const FETCHES_SOUNDS: bool = cfg!(feature = "audio");

pub(crate) fn offers_assets() -> bool {
    missing() == 0 || missing() & piece::OBJECTS != 0
}

pub(crate) fn offers_sounds() -> bool {
    FETCHES_SOUNDS && (missing() == 0 || missing() & piece::SOUNDS != 0)
}

pub(crate) const FETCHES_SINGLEPLAYER: bool = cfg!(singleplayer);

pub(crate) fn offers_singleplayer() -> bool {
    FETCHES_SINGLEPLAYER && (missing() == 0 || missing() & piece::SINGLEPLAYER != 0)
}

pub(crate) fn jar_for_singleplayer() -> bool {
    offers_singleplayer() && !offers_assets()
}

pub(crate) struct Download {
    stage: AtomicU8,
    done: AtomicU64,
    total: AtomicU64,
    cancel: AtomicBool,
    error: Mutex<(Key, &'static str)>,
    sound_done: AtomicU64,
    sound_total: AtomicU64,
    sound_active: AtomicBool,
    sound_skip: AtomicBool,
    #[cfg(feature = "audio")]
    sound_small: AtomicBool,
    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    sound_run: AtomicU32,
    singleplayer: AtomicBool,
}

pub(crate) fn download() -> &'static Download {
    static D: OnceLock<Download> = OnceLock::new();
    D.get_or_init(|| Download {
        stage: AtomicU8::new(0),
        done: AtomicU64::new(0),
        total: AtomicU64::new(0),
        cancel: AtomicBool::new(false),
        error: Mutex::new((Key::NONE, "")),
        sound_done: AtomicU64::new(0),
        sound_total: AtomicU64::new(0),
        sound_active: AtomicBool::new(false),
        sound_skip: AtomicBool::new(false),
        #[cfg(feature = "audio")]
        sound_small: AtomicBool::new(false),
        #[cfg(all(feature = "audio", target_arch = "wasm32"))]
        sound_run: AtomicU32::new(0),
        singleplayer: AtomicBool::new(false),
    })
}

static MISSING: AtomicU8 = AtomicU8::new(0);

fn missing() -> u8 {
    MISSING.load(Ordering::Relaxed)
}

#[cfg(not(target_arch = "wasm32"))]
static WANTED: AtomicU8 = AtomicU8::new(0);

#[cfg(not(target_arch = "wasm32"))]
static MOUNTED_INDEX: Mutex<Option<String>> = Mutex::new(None);

static RESTART_PENDING: AtomicBool = AtomicBool::new(false);

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
static SOUNDS_FETCHED: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "audio")]
static SOUNDS_UPGRADE: AtomicBool = AtomicBool::new(false);

#[cfg(feature = "audio")]
pub(crate) fn sounds_upgrade() -> bool {
    SOUNDS_UPGRADE.load(Ordering::Relaxed)
}

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
static SOUNDS_SKIPPED: AtomicBool = AtomicBool::new(false);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn check_missing() -> bool {
    #[cfg(feature = "audio")]
    {
        SOUNDS_SKIPPED.store(false, Ordering::Relaxed);
        crate::platform::storage::SOUNDS_SKIPPED.store("");
    }
    if !crate::platform::assets::archive::active() {
        return false;
    }
    let index = MOUNTED_INDEX.lock().unwrap().clone();
    #[cfg_attr(not(any(singleplayer, feature = "audio")), allow(unused_mut))]
    let mut missing =
        (WANTED.load(Ordering::Relaxed) | wanted_sounds()) & !present(index.as_deref());
    #[cfg(feature = "audio")]
    {
        let upgrade = index
            .as_deref()
            .is_some_and(|id| crate::audio::store::installed_set(id) == Some(Set::Small));
        SOUNDS_UPGRADE.store(upgrade, Ordering::Relaxed);
        if upgrade {
            missing |= piece::SOUNDS;
        }
    }
    #[cfg(singleplayer)]
    if !crate::singleplayer::worldgen_data::available() {
        missing |= piece::SINGLEPLAYER;
    }
    MISSING.store(missing, Ordering::Relaxed);
    if missing != 0 {
        log_info!(
            "assets",
            "pieces missing ({missing:#b}); offering them again"
        );
        download().rewind();
    }
    missing != 0
}

#[cfg(singleplayer)]
pub(crate) fn offer_singleplayer() {
    MISSING.store(piece::SINGLEPLAYER, Ordering::Relaxed);
    #[cfg(feature = "audio")]
    SOUNDS_UPGRADE.store(false, Ordering::Relaxed);
    download().rewind();
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn check_missing() -> bool {
    use crate::platform::assets::archive;

    if !archive::active() || RESTART_PENDING.load(Ordering::Relaxed) {
        return false;
    }
    #[cfg_attr(not(feature = "audio"), allow(unused_mut))]
    let mut missing = wanted_objects(archive::get);
    #[cfg(feature = "audio")]
    {
        let set = crate::audio::running_set();
        SOUNDS_UPGRADE.store(set == Some(Set::Small), Ordering::Relaxed);
        if set != Some(Set::Full) {
            missing |= piece::SOUNDS;
        }
    }
    if missing == 0 {
        return false;
    }
    log_info!(
        "assets",
        "the archive lacks pieces ({missing:#b}); offering them"
    );
    MISSING.store(missing, Ordering::Relaxed);
    download().rewind();
    true
}

#[cfg(feature = "audio")]
static CAPTIONS_FETCHING: AtomicBool = AtomicBool::new(false);

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
fn uncaptioned() -> Option<String> {
    let index = MOUNTED_INDEX.lock().unwrap().clone()?;
    crate::audio::store::uncaptioned(&index)
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
fn uncaptioned() -> Option<String> {
    if RESTART_PENDING.load(Ordering::Relaxed) || crate::audio::running_set() != Some(Set::Small) {
        return None;
    }
    crate::audio::installed_defs().filter(|text| crate::audio::subset::uncaptioned(text))
}

#[cfg(feature = "audio")]
pub(crate) fn request_captions() -> bool {
    if uncaptioned().is_none() {
        return false;
    }
    if CAPTIONS_FETCHING.swap(true, Ordering::Relaxed) {
        return true;
    }
    log_info!("assets", "fetching the subtitles the sound set lacks");
    super::language::spawn("captions", || async {
        if let Err(e) = fetch_captions().await {
            log_warn!(
                "assets",
                "no subtitles for the missing sounds: {}",
                e.detail
            );
        }
        CAPTIONS_FETCHING.store(false, Ordering::Relaxed);
    });
    true
}

#[cfg(feature = "audio")]
async fn fetch_captions() -> Result<(), Failure> {
    let index = super::language::fetch_index().await?;
    let Some(full) = fetch_sound_defs(&index, &|| false).await? else {
        return Ok(());
    };
    let Some(old) = uncaptioned() else {
        return Ok(());
    };
    let text = crate::audio::subset::add_captions(&old, &full)
        .map_err(|e| Failure::new(SOUNDS_PARSE, e))?;
    #[cfg(not(target_arch = "wasm32"))]
    {
        let Some(id) = MOUNTED_INDEX.lock().unwrap().clone() else {
            return Ok(());
        };
        crate::audio::store::save_small_defs(&id, &text)
            .map_err(|e| Failure::new(CANNOT_WRITE, e))?;
        crate::audio::packs_changed();
    }
    #[cfg(target_arch = "wasm32")]
    {
        let mut entries = transfer::current_entries();
        entries.retain(|(key, _)| key.as_str() != crate::audio::store::DEFS_KEY);
        entries.push((
            crate::audio::store::DEFS_KEY.to_owned(),
            text.clone().into_bytes(),
        ));
        store_and_keep(crate::ASSET_VERSION, entries, "subtitles")?;
        crate::audio::replace_defs(text);
    }
    Ok(())
}

#[cfg(feature = "asset_download")]
pub(super) fn archived_languages() -> Option<&'static [u8]> {
    crate::platform::assets::archive::get(LANGUAGES_KEY)
}

pub(crate) fn adopt_sounds() {
    #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
    if SOUNDS_FETCHED.swap(false, Ordering::Relaxed)
        && let Some(id) = MOUNTED_INDEX.lock().unwrap().clone()
    {
        crate::audio::init(&id);
    }
}

pub(crate) fn needs_restart() -> bool {
    RESTART_PENDING.load(Ordering::Relaxed)
}

impl Download {
    pub(crate) fn stage(&self) -> Stage {
        Stage::from_code(self.stage.load(Ordering::Relaxed))
    }

    pub(crate) fn progress(&self) -> (u64, u64) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn error(&self) -> &'static str {
        let (key, english) = *self.error.lock().unwrap();
        key.or(english)
    }

    pub(crate) fn network_failed(&self) -> bool {
        self.error.lock().unwrap().0 == NETWORK_FAILURE
    }

    pub(crate) fn sound_progress(&self) -> (u64, u64) {
        (
            self.sound_done.load(Ordering::Relaxed),
            self.sound_total.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn sounds_skipped(&self) -> bool {
        self.sound_skip.load(Ordering::Relaxed)
    }

    pub(crate) fn sounds_running(&self) -> bool {
        FETCHES_SOUNDS
            && self.sound_active.load(Ordering::Relaxed)
            && !self.sound_skip.load(Ordering::Relaxed)
    }

    pub(crate) fn skip_sounds(&self) {
        self.sound_skip.store(true, Ordering::Relaxed);
    }

    pub(crate) fn saves_singleplayer(&self) -> bool {
        self.singleplayer.load(Ordering::Relaxed)
    }

    fn set(&self, stage: Stage) {
        self.stage.store(stage.code(), Ordering::Relaxed);
    }

    fn fail(&self, short: impl Phrase, detail: impl std::fmt::Display) {
        log_warn!("assets", "download failed: {detail}");
        let (english, key) = short.split();
        *self.error.lock().unwrap() = (key, english);
        self.set(Stage::Failed);
    }

    pub(crate) fn report_failure(&self, short: Key, detail: impl std::fmt::Display) {
        self.fail(short, detail);
    }

    pub(crate) fn start(
        &'static self,
        version: String,
        sounds: bool,
        small_sounds: bool,
        singleplayer: bool,
    ) {
        if matches!(
            self.stage(),
            Stage::Asking
                | Stage::Downloading
                | Stage::Extracting
                | Stage::Fetching
                | Stage::Sounds
        ) {
            return;
        }
        self.cancel.store(false, Ordering::Relaxed);
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.sound_done.store(0, Ordering::Relaxed);
        self.sound_total.store(0, Ordering::Relaxed);
        self.sound_skip.store(!sounds, Ordering::Relaxed);
        #[cfg(feature = "audio")]
        self.sound_small.store(small_sounds, Ordering::Relaxed);
        #[cfg(not(feature = "audio"))]
        let _ = small_sounds;
        #[cfg(all(feature = "audio", target_arch = "wasm32"))]
        self.sound_run.fetch_add(1, Ordering::Relaxed);
        self.singleplayer
            .store(FETCHES_SINGLEPLAYER && singleplayer, Ordering::Relaxed);
        *self.error.lock().unwrap() = (Key::NONE, "");
        self.set(Stage::Asking);

        #[cfg(target_arch = "wasm32")]
        crate::platform::executor::spawn(async move { self.run(&version).await });

        #[cfg(not(target_arch = "wasm32"))]
        std::thread::Builder::new()
            .name("asset-download".into())
            .spawn(move || crate::platform::executor::block_on(self.run(&version)))
            .ok();
    }

    #[cfg_attr(all(target_arch = "wasm32", not(feature = "audio")), allow(dead_code))]
    fn rewind(&self) {
        if matches!(self.stage(), Stage::Done | Stage::Cancelled | Stage::Failed) {
            self.set(Stage::Idle);
        }
    }

    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    async fn run(&'static self, version: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let missing = MISSING.load(Ordering::Relaxed);
            if missing != 0 {
                let result = self.repair(version, missing).await;
                self.settle(result, "the missing pieces");
                return;
            }
        }
        #[cfg(target_arch = "wasm32")]
        if missing() & piece::OBJECTS != 0 {
            let result = self
                .repair_web_objects(version, missing() & piece::OBJECTS)
                .await;
            #[cfg(feature = "audio")]
            let result = match result {
                Ok(true) if missing() & piece::SOUNDS != 0 => self.repair_web_sounds(version).await,
                other => other,
            };
            self.settle(result, "the missing objects");
            return;
        }
        #[cfg(all(singleplayer, target_arch = "wasm32"))]
        if missing() & piece::SINGLEPLAYER != 0 {
            let result = if self.saves_singleplayer() {
                self.repair_web_singleplayer(version).await
            } else {
                Ok(true)
            };
            self.settle(result, "the singleplayer part");
            return;
        }
        #[cfg(all(feature = "audio", target_arch = "wasm32"))]
        if missing() & piece::SOUNDS != 0 {
            let result = self.repair_web_sounds(version).await;
            self.settle(result, "the sounds");
            return;
        }
        let result = self.install(version).await;
        self.settle(result, version);
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn repair(&'static self, version: &str, missing: u8) -> Result<bool, Failure> {
        #[cfg(feature = "audio")]
        let missing = if sounds_upgrade() && self.sound_skip.load(Ordering::Relaxed) {
            missing & !piece::SOUNDS
        } else {
            missing
        };
        if missing == 0 {
            return Ok(true);
        }
        let mounted = MOUNTED_INDEX.lock().unwrap().clone();
        let meta = version_meta(version).await?;

        #[cfg(singleplayer)]
        if missing & piece::SINGLEPLAYER != 0
            && self.saves_singleplayer()
            && !self.repair_singleplayer(&meta).await?
        {
            return Ok(false);
        }
        if missing & !piece::SINGLEPLAYER == 0 {
            return Ok(true);
        }

        let index_url = index_url(&meta)?;
        let index_id = meta["assetIndex"]["id"]
            .as_str()
            .ok_or_else(|| Failure::plain(NO_INDEX))?;

        if mounted.as_deref() != Some(index_id) {
            log_warn!(
                "assets",
                "the installed set names index {mounted:?} and Mojang names {index_id}; \
                 installing the whole set"
            );
            RESTART_PENDING.store(true, Ordering::Relaxed);
            return self.install(version).await;
        }

        if missing & piece::OBJECTS != 0 {
            let want = WANTED.load(Ordering::Relaxed);
            let index = get_json(index_url).await?;
            let Some(objects) = self
                .fetch_objects(&index, |key| object_wanted(want, key))
                .await?
            else {
                return Ok(false);
            };
            store::save_index(index_id, &pack(objects))
                .map_err(|e| Failure::new(CANNOT_WRITE, e))?;
            RESTART_PENDING.store(true, Ordering::Relaxed);
        }

        #[cfg(feature = "audio")]
        if missing & piece::SOUNDS != 0 {
            self.set(Stage::Sounds);
            let fetched = self.install_sounds(index_url, index_id).await;
            if !self.settle_sounds(fetched)? {
                return Ok(false);
            }
            if crate::audio::store::installed(index_id) {
                SOUNDS_FETCHED.store(true, Ordering::Relaxed);
            }
        }
        Ok(true)
    }

    #[cfg(all(singleplayer, not(target_arch = "wasm32")))]
    async fn repair_singleplayer(&self, meta: &serde_json::Value) -> Result<bool, Failure> {
        let Some(part) = self.jar_singleplayer(meta).await? else {
            return Ok(false);
        };
        crate::singleplayer::worldgen_data::install(&part)
            .map_err(|e| Failure::new(CANNOT_WRITE, e))?;
        Ok(true)
    }

    #[cfg(singleplayer)]
    async fn jar_singleplayer(
        &self,
        meta: &serde_json::Value,
    ) -> Result<Option<Vec<(String, Vec<u8>)>>, Failure> {
        let (url, sha1, size) = client_jar(meta)?;
        self.total.store(size, Ordering::Relaxed);
        let Some(jar) = self.fetch_jar(url, sha1, size).await? else {
            return Ok(None);
        };
        Ok(self
            .collect(&jar, false, true)?
            .map(|collected| collected.singleplayer))
    }

    fn settle(&self, result: Result<bool, Failure>, what: &str) {
        match result {
            Ok(true) => {
                crate::log_debug!("assets", "{what} installed");
                self.set(Stage::Done);
            }
            Ok(false) => {
                crate::log_debug!("assets", "download cancelled");
                self.done.store(0, Ordering::Relaxed);
                self.total.store(0, Ordering::Relaxed);
                self.set(Stage::Cancelled);
            }
            Err(e) => self.fail(e.phrase(), e.detail),
        }
    }

    async fn install(&'static self, version: &str) -> Result<bool, Failure> {
        log_info!("assets", "asking Mojang about {version}");
        self.set(Stage::Asking);
        let meta = version_meta(version).await?;

        #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
        let sounds = SoundTask::spawn(self, &meta)?;

        let (url, sha1, size) = client_jar(&meta)?;

        let id = meta["assetIndex"]["id"]
            .as_str()
            .ok_or_else(|| Failure::plain(NO_INDEX))?;
        let index = get_json(index_url(&meta)?).await?;
        let kept = Kept::current();
        #[cfg(all(feature = "audio", target_arch = "wasm32"))]
        let web_sounds = WebSounds::spawn(self, index.clone());
        let expected = expected_objects(id) & !kept.objects;
        let objects_size =
            listed_size(&listed_objects(&index, |key| object_wanted(expected, key))?);
        self.total.store(size + objects_size, Ordering::Relaxed);

        let Some(jar) = self.fetch_jar(url, sha1, size).await? else {
            return Ok(false);
        };

        let singleplayer = self.saves_singleplayer();
        let Some(collected) = self.collect(&jar, true, singleplayer)? else {
            return Ok(false);
        };
        drop(jar);
        #[cfg(all(singleplayer, not(target_arch = "wasm32")))]
        if singleplayer {
            crate::singleplayer::worldgen_data::install(&collected.singleplayer)
                .map_err(|e| Failure::new(CANNOT_WRITE, e))?;
        }
        let mut entries = collected.base;
        #[cfg(target_arch = "wasm32")]
        entries.extend(collected.singleplayer);

        let wants_objects = wanted_objects(|key| {
            entries
                .iter()
                .find(|(k, _)| k.as_str() == key)
                .map(|(_, bytes)| bytes.as_slice())
        }) & !kept.objects;
        let wants_sounds = cfg!(feature = "audio");
        let wants_languages = cfg!(feature = "asset_download");
        let mut index_id = None;
        if wants_objects != 0 || wants_sounds || wants_languages {
            #[cfg(feature = "asset_download")]
            if !kept.languages {
                match super::language::table_from_index(&index, &|| self.cancelled()).await {
                    Ok(Some(table)) => entries.push((LANGUAGES_KEY.to_owned(), table)),
                    Ok(None) => return Ok(false),
                    Err(e) => log_warn!("assets", "no language list: {}", e.detail),
                }
            }

            if wants_objects != 0 {
                let held =
                    store::index_keys(id).map_or(0, |keys| objects_hold(|key| keys.contains(key)));
                if wants_objects & !held == 0 {
                    log_info!("assets", "objects layer {id} is already installed");
                } else {
                    let wanted = |key: &str| object_wanted(wants_objects, key);
                    let objects = match self.fetch_objects(&index, wanted).await {
                        Ok(Some(objects)) => objects,
                        Ok(None) => return Ok(false),
                        #[cfg(target_arch = "wasm32")]
                        Err(e) => {
                            log_warn!("assets", "no objects layer: {}", e.detail);
                            Vec::new()
                        }
                        #[cfg(not(target_arch = "wasm32"))]
                        Err(e) => return Err(e),
                    };
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        let packed = pack(objects);
                        store::save_index(id, &packed)
                            .map_err(|e| Failure::new(CANNOT_WRITE, e))?;
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        let count = objects.len();
                        fold(&mut entries, objects);
                        log_info!("assets", "folded {count} objects into the archive");
                    }
                }
            }
            #[cfg(all(feature = "audio", target_arch = "wasm32"))]
            match web_sounds.finish().await {
                Ok(Some(sounds)) => {
                    crate::platform::storage::SOUNDS_FAILED.store("");
                    if let WebSoundSet::Small(sounds) = sounds {
                        entries.extend(sounds);
                    }
                }
                Ok(None) if self.cancelled() => return Ok(false),
                Ok(None) => {
                    crate::platform::storage::SOUNDS_FAILED.store("");
                    crate::log_debug!("assets", "installing without sounds");
                }
                Err(e) => {
                    crate::platform::storage::SOUNDS_FAILED.store("1");
                    log_warn!("assets", "no sounds: {}", e.detail);
                    self.skip_sounds();
                }
            }
            index_id = (!cfg!(target_arch = "wasm32")).then(|| id.to_owned());
        }
        self.total
            .store(self.done.load(Ordering::Relaxed), Ordering::Relaxed);

        #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
        if !sounds.finish()? {
            return Ok(false);
        }

        let had_kept = !kept.entries.is_empty();
        fold(&mut entries, kept.entries);
        entries.retain(|(k, _)| k != META_KEY);
        entries.push((META_KEY.to_owned(), meta_blob(version, index_id.as_deref())));
        let packed = pack(entries);
        store::save_version(version, &packed).map_err(|e| Failure::new(CANNOT_WRITE, e))?;
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        if had_kept {
            transfer::forget_kept();
        }
        #[cfg(not(all(target_arch = "wasm32", feature = "asset_download")))]
        let _ = had_kept;
        #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
        if let Err(e) = call_page("keepStoredAssets") {
            log_warn!("assets", "{e}; the assets last until the tab closes");
        }
        Ok(true)
    }

    async fn fetch_jar(
        &self,
        url: &str,
        sha1: &str,
        size: u64,
    ) -> Result<Option<Vec<u8>>, Failure> {
        log_info!("assets", "downloading {size} bytes from {url}");
        self.done.store(0, Ordering::Relaxed);
        self.set(Stage::Downloading);

        let mut reported = 0u64;
        let mut progress = |done: u64, total: u64| {
            if done < reported {
                reported = 0;
            }
            self.done.store(done, Ordering::Relaxed);
            if done >= reported + REPORT_STEP {
                reported = done;
                log_info!("assets", "jar: {}", progress_line(done, total.max(size)));
            }
            !self.cancelled()
        };
        let body = match crate::platform::http::get_bytes(url, size, &mut progress).await {
            Ok(body) => Ok(body),
            Err(e) => match fallback_url(url) {
                Some(proxied) => {
                    log_warn!("assets", "jar: {e}; retrying through the proxy");
                    crate::platform::http::get_bytes(&proxied, size, &mut progress).await
                }
                None => Err(e),
            },
        }
        .map_err(|e| Failure::http(INTERRUPTED, e))?;

        let bytes = match body {
            crate::platform::http::Fetched::Body(bytes) => bytes,
            crate::platform::http::Fetched::Cancelled => return Ok(None),
        };

        let got = sha1_hex(&bytes);
        if !sha1.is_empty() && got != sha1 {
            return Err(Failure::new(
                DOWNLOAD_DAMAGED,
                format!("sha1 {got}, expected {sha1}"),
            ));
        }
        Ok(Some(bytes))
    }

    fn collect(
        &self,
        jar: &[u8],
        base: bool,
        singleplayer: bool,
    ) -> Result<Option<Collected>, Failure> {
        let entries = zip::entries(jar).map_err(|e| Failure::new(JAR_UNREADABLE, e))?;

        self.set(Stage::Extracting);
        log_info!("assets", "reading {} entries", entries.len());

        let mut out = Collected::default();
        for entry in &entries {
            if self.cancelled() {
                return Ok(None);
            }

            let Some(key) = jar_key(&entry.name) else {
                continue;
            };
            if key.is_empty() || key.ends_with('/') {
                continue;
            }
            let into = match part(&key) {
                Some(Part::Base) if base => &mut out.base,
                Some(Part::Singleplayer) if singleplayer => &mut out.singleplayer,
                _ => continue,
            };
            let bytes = zip::read(jar, entry).map_err(|e| Failure::new(JAR_UNREADABLE, e))?;
            into.push((key, bytes));
        }

        if base && let Some(entry) = entries.iter().find(|e| e.name == PACK_ICON_SOURCE) {
            let bytes = zip::read(jar, entry).map_err(|e| Failure::new(JAR_UNREADABLE, e))?;
            out.base.push((PACK_ICON_KEY.to_owned(), bytes));
        }

        let bytes: usize = out
            .base
            .iter()
            .chain(&out.singleplayer)
            .map(|(_, b)| b.len())
            .sum();
        log_info!(
            "assets",
            "kept {} entries, {} of them for singleplayer, {bytes} bytes",
            out.base.len() + out.singleplayer.len(),
            out.singleplayer.len()
        );
        Ok(Some(out))
    }

    async fn fetch_objects(
        &self,
        index: &serde_json::Value,
        want: impl Fn(&str) -> bool,
    ) -> Result<Option<Vec<(String, Vec<u8>)>>, Failure> {
        self.set(Stage::Fetching);

        let wanted = listed_objects(index, want)?;
        let total = listed_size(&wanted);
        let mut done = self.done.load(Ordering::Relaxed);
        self.total.store(done + total, Ordering::Relaxed);
        log_info!("assets", "fetching {} objects, {total} bytes", wanted.len());

        let mut out = Vec::with_capacity(wanted.len());
        for (key, hash, _) in wanted {
            if self.cancelled() {
                return Ok(None);
            }
            let url = object_url(&hash);
            let body = crate::platform::http::get_bytes(&url, 0, &mut |_, _| !self.cancelled())
                .await
                .map_err(|e| Failure::http(NO_ANSWER, e))?;
            let bytes = match body {
                crate::platform::http::Fetched::Body(bytes) => bytes,
                crate::platform::http::Fetched::Cancelled => return Ok(None),
            };

            let got = sha1_hex(&bytes);
            if got != hash {
                return Err(Failure::new(
                    ASSET_DAMAGED,
                    format!("{key}: sha1 {got}, expected {hash}"),
                ));
            }

            done += bytes.len() as u64;
            self.done.store(done, Ordering::Relaxed);
            out.push((key, bytes));
        }
        Ok(Some(out))
    }

    #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
    fn settle_sounds(&self, result: Result<bool, Failure>) -> Result<bool, Failure> {
        match result {
            Ok(false) if !self.cancelled() => {
                crate::log_debug!(
                    "assets",
                    "sounds skipped; the client will be silent until asked again"
                );
                SOUNDS_SKIPPED.store(true, Ordering::Relaxed);
                crate::platform::storage::SOUNDS_SKIPPED.store("1");
                Ok(true)
            }
            other => other,
        }
    }

    #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
    async fn install_sounds(&self, index_url: &str, index_id: &str) -> Result<bool, Failure> {
        if let Some(installed) = crate::audio::store::installed_set(index_id)
            && (installed == Set::Full || self.sound_set() == Set::Small)
        {
            crate::log_debug!(
                "assets",
                "the sound set for index {index_id} is installed ({installed:?})"
            );
            return Ok(true);
        }
        if self.sound_skip.load(Ordering::Relaxed) {
            return Ok(false);
        }
        self.sound_active.store(true, Ordering::Relaxed);
        let result = self.fetch_sounds(index_url, index_id).await;
        self.sound_active.store(false, Ordering::Relaxed);
        result
    }

    #[cfg(feature = "audio")]
    fn sound_set(&self) -> Set {
        if self.sound_small.load(Ordering::Relaxed) {
            Set::Small
        } else {
            Set::Full
        }
    }

    #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
    async fn fetch_sounds(&self, index_url: &str, index_id: &str) -> Result<bool, Failure> {
        use std::sync::atomic::AtomicUsize;

        let index = get_json(index_url).await?;

        let Some(defs_text) = fetch_sound_defs(&index, &|| self.cancelled()).await? else {
            return Ok(false);
        };
        let set = self.sound_set();
        let defs_text = if set == Set::Small {
            crate::audio::subset::trim(&defs_text).map_err(|e| Failure::new(SOUNDS_PARSE, e))?
        } else {
            defs_text
        };
        let defs = crate::audio::defs::Defs::parse(&defs_text)
            .map_err(|e| Failure::new(SOUNDS_PARSE, e))?;
        let wanted = sound_files(&index, &defs);
        let total = listed_size(&wanted);
        self.sound_total.store(total, Ordering::Relaxed);
        log_info!(
            "assets",
            "{set:?} sound set: {} events, {} files, {total} bytes",
            defs.len(),
            wanted.len()
        );

        let workers = std::thread::available_parallelism()
            .map_or(4, |n| n.get())
            .clamp(2, 8);
        let next = AtomicUsize::new(0);
        let done = AtomicU64::new(0);
        let collected: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::with_capacity(wanted.len()));
        let failed: Mutex<Option<Failure>> = Mutex::new(None);

        std::thread::scope(|scope| {
            for _ in 0..workers.min(wanted.len().max(1)) {
                scope.spawn(|| {
                    loop {
                        if self.cancelled()
                            || self.sound_skip.load(Ordering::Relaxed)
                            || failed.lock().is_ok_and(|f| f.is_some())
                        {
                            return;
                        }
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some((key, hash, _)) = wanted.get(at) else {
                            return;
                        };
                        let url = object_url(hash);
                        let bytes = match crate::platform::http::get_bytes_blocking(&url) {
                            Ok(bytes) => bytes,
                            Err(e) => {
                                *failed.lock().unwrap() = Some(Failure::http(SOUND_FETCH, e));
                                return;
                            }
                        };
                        let got = sha1_hex(&bytes);
                        if got != *hash {
                            *failed.lock().unwrap() = Some(Failure::new(
                                SOUND_DAMAGED,
                                format!("{key}: sha1 {got}, expected {hash}"),
                            ));
                            return;
                        }
                        let so_far = done.fetch_add(bytes.len() as u64, Ordering::Relaxed)
                            + bytes.len() as u64;
                        self.sound_done.store(so_far, Ordering::Relaxed);
                        collected.lock().unwrap().push((key.clone(), bytes));
                    }
                });
            }
        });

        if let Some(failure) = failed.lock().unwrap().take() {
            return Err(failure);
        }
        if self.cancelled() || self.sound_skip.load(Ordering::Relaxed) {
            return Ok(false);
        }

        let entries = collected.into_inner().unwrap();
        log_info!("assets", "packing {} sounds", entries.len());
        let packed = pack(entries);
        crate::audio::store::save(index_id, set, &packed, &defs_text)
            .map_err(|e| Failure::new(CANNOT_WRITE, e))?;
        Ok(true)
    }

    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    async fn web_sound_run(&self, index: &serde_json::Value, run: u32) -> WebSoundResult {
        let skipped = self.sound_skip.load(Ordering::Relaxed);
        if (skipped || self.sound_set() == Set::Small)
            && self.sound_run.load(Ordering::Relaxed) == run
            && crate::audio::running_set() != Some(Set::Full)
        {
            crate::audio::full::discard().await;
        }
        if skipped {
            return Ok(None);
        }
        self.sound_active.store(true, Ordering::Relaxed);
        let result = match self.sound_set() {
            Set::Small => self
                .fetch_web_sounds(index, run)
                .await
                .map(|entries| entries.map(WebSoundSet::Small)),
            Set::Full => self
                .fetch_full_web_sounds(index, run)
                .await
                .map(|set| set.map(WebSoundSet::Full)),
        };
        if self.sound_run.load(Ordering::Relaxed) == run {
            self.sound_active.store(false, Ordering::Relaxed);
            if matches!(result, Ok(None)) && self.sound_set() == Set::Full {
                crate::audio::full::discard().await;
            }
        }
        result
    }

    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    fn sounds_stopped(&self, run: u32) -> bool {
        self.cancelled()
            || self.sound_skip.load(Ordering::Relaxed)
            || self.sound_run.load(Ordering::Relaxed) != run
    }

    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    async fn fetch_web_sounds(
        &self,
        index: &serde_json::Value,
        run: u32,
    ) -> Result<Option<Vec<(String, Vec<u8>)>>, Failure> {
        use crate::audio::{compact, store, subset};

        let stopped = || self.sounds_stopped(run);
        let Some(full) = fetch_sound_defs(index, &stopped).await? else {
            return Ok(None);
        };
        let trimmed = subset::trim(&full).map_err(|e| Failure::new(SOUNDS_PARSE, e))?;
        let defs =
            crate::audio::defs::Defs::parse(&trimmed).map_err(|e| Failure::new(SOUNDS_PARSE, e))?;
        let wanted = sound_files(index, &defs);
        let total = listed_size(&wanted);
        self.sound_total.store(total, Ordering::Relaxed);
        log_info!(
            "assets",
            "{} sound events, {} files, {total} bytes",
            defs.len(),
            wanted.len()
        );

        let mut out = Vec::with_capacity(wanted.len() + 1);
        let (mut done, mut stored) = (0u64, 0u64);
        for batch in wanted.chunks(SOUND_BATCH) {
            let Some(arrived) = fetch_zip(batch, &stopped).await? else {
                return Ok(None);
            };
            for (key, hash, _) in batch {
                let bytes = match arrived.get(hash) {
                    Some(bytes) => bytes.clone(),
                    None => match get_object(hash, &stopped).await? {
                        Some(bytes) => bytes,
                        None => return Ok(None),
                    },
                };
                done += bytes.len() as u64;
                self.sound_done.store(done, Ordering::Relaxed);
                let compacted = compact::compact(key, &bytes).await;
                let kept = compacted.unwrap_or(bytes);
                stored += kept.len() as u64;
                out.push((store::archive_key(key), kept));
            }
        }
        log_info!(
            "assets",
            "sounds: {done} bytes fetched, {stored} bytes stored"
        );
        out.push((store::DEFS_KEY.to_owned(), trimmed.into_bytes()));
        Ok(Some(out))
    }

    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    async fn fetch_full_web_sounds(
        &self,
        index: &serde_json::Value,
        run: u32,
    ) -> Result<Option<crate::audio::store::Sounds>, Failure> {
        use crate::audio::full;

        let Some(defs_text) = fetch_sound_defs(index, &|| self.sounds_stopped(run)).await? else {
            return Ok(None);
        };
        let defs = crate::audio::defs::Defs::parse(&defs_text)
            .map_err(|e| Failure::new(SOUNDS_PARSE, e))?;
        let wanted = sound_files(index, &defs);
        let total = listed_size(&wanted);
        let files = wanted
            .iter()
            .map(|(key, hash, _)| (key.clone(), hash.clone()))
            .collect();

        let held = full::begin()
            .await
            .map_err(|e| Failure::new(SOUNDS_NOT_KEPT, e))?;
        if self.sounds_stopped(run) {
            return Ok(None);
        }
        let (here, rest): (Vec<Listed>, Vec<Listed>) = wanted
            .into_iter()
            .partition(|(_, hash, _)| held.contains(hash));
        self.sound_done.store(listed_size(&here), Ordering::Relaxed);
        self.sound_total.store(total, Ordering::Relaxed);
        log_info!(
            "assets",
            "full sound set: {} events, {} files, {total} bytes, {} files already stored",
            defs.len(),
            here.len() + rest.len(),
            here.len()
        );

        let (large, small): (Vec<Listed>, Vec<Listed>) = rest
            .into_iter()
            .partition(|(_, _, size)| *size > SOUND_ALONE);
        let stored = std::cell::Cell::new(0u64);
        let large: Vec<&[Listed]> = large.chunks(1).collect();
        if !self
            .store_sounds(&sound_batches(&small), SMALL_LANES, run, &stored)
            .await?
            || !self.store_sounds(&large, LARGE_LANES, run, &stored).await?
        {
            return Ok(None);
        }
        log_info!(
            "assets",
            "full sound set: {} bytes stored this run",
            stored.get()
        );
        full::finish(defs_text, files)
            .await
            .map(Some)
            .map_err(|e| Failure::new(SOUNDS_NOT_KEPT, e))
    }

    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    async fn store_sounds(
        &self,
        batches: &[&[Listed]],
        lanes: usize,
        run: u32,
        stored: &std::cell::Cell<u64>,
    ) -> Result<bool, Failure> {
        use std::task::Poll;

        let next = std::cell::Cell::new(0);
        let mut lanes: Vec<_> = (0..lanes)
            .map(|_| Box::pin(self.sound_lane(batches, &next, run, stored)))
            .collect();
        let mut whole = true;
        std::future::poll_fn(|cx| {
            let mut at = 0;
            while at < lanes.len() {
                match lanes[at].as_mut().poll(cx) {
                    Poll::Ready(Err(e)) => return Poll::Ready(Err(e)),
                    Poll::Ready(Ok(done)) => {
                        whole &= done;
                        drop(lanes.swap_remove(at));
                    }
                    Poll::Pending => at += 1,
                }
            }
            if lanes.is_empty() {
                Poll::Ready(Ok(whole))
            } else {
                Poll::Pending
            }
        })
        .await
    }

    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    async fn sound_lane(
        &self,
        batches: &[&[Listed]],
        next: &std::cell::Cell<usize>,
        run: u32,
        stored: &std::cell::Cell<u64>,
    ) -> Result<bool, Failure> {
        let stopped = || self.sounds_stopped(run);
        while let Some(batch) = batches.get(next.replace(next.get() + 1)) {
            let mut arrived = std::collections::HashMap::new();
            if batch.len() > 1 {
                match fetch_zip(batch, &stopped).await? {
                    Some(files) => arrived = files,
                    None => return Ok(false),
                }
            }
            for (_, hash, _) in *batch {
                let bytes = match arrived.remove(hash) {
                    Some(bytes) => bytes,
                    None => match get_object(hash, &stopped).await? {
                        Some(bytes) => bytes,
                        None => return Ok(false),
                    },
                };
                let size = crate::audio::full::put(hash, &bytes)
                    .await
                    .map_err(|e| Failure::new(SOUNDS_NOT_KEPT, e))?;
                if stopped() {
                    return Ok(false);
                }
                stored.set(stored.get() + size);
                self.sound_done
                    .fetch_add(bytes.len() as u64, Ordering::Relaxed);
            }
        }
        Ok(true)
    }

    #[cfg(target_arch = "wasm32")]
    async fn repair_web_objects(
        &'static self,
        version: &str,
        missing: u8,
    ) -> Result<bool, Failure> {
        let index = asset_index(version).await?;
        let Some(objects) = self
            .fetch_objects(&index, |key| object_wanted(missing, key))
            .await?
        else {
            return Ok(false);
        };
        if objects.is_empty() {
            return Err(Failure::plain(NONE_LISTED));
        }

        let mut entries = transfer::current_entries();
        fold(&mut entries, objects);
        store_and_keep(version, entries, "assets")?;
        MISSING.fetch_and(!piece::OBJECTS, Ordering::Relaxed);
        RESTART_PENDING.store(true, Ordering::Relaxed);
        Ok(true)
    }

    #[cfg(all(singleplayer, target_arch = "wasm32"))]
    async fn repair_web_singleplayer(&'static self, version: &str) -> Result<bool, Failure> {
        let meta = version_meta(version).await?;
        let Some(part) = self.jar_singleplayer(&meta).await? else {
            return Ok(false);
        };
        let mut entries = transfer::current_entries();
        fold(&mut entries, part);
        store::save_version(version, &pack(entries)).map_err(|e| Failure::new(CANNOT_WRITE, e))?;
        if call_page("keepStoredAssetsAndReload").is_err() {
            if let Err(e) = call_page("keepStoredAssets") {
                log_warn!("assets", "{e}; the assets last until the tab closes");
            }
        }
        MISSING.store(0, Ordering::Relaxed);
        RESTART_PENDING.store(true, Ordering::Relaxed);
        Ok(true)
    }

    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    async fn repair_web_sounds(&'static self, version: &str) -> Result<bool, Failure> {
        use crate::audio::store as sounds_store;

        let index = asset_index(version).await?;
        self.set(Stage::Sounds);
        let run = self.sound_run.load(Ordering::Relaxed);
        let sounds = match self.web_sound_run(&index, run).await? {
            Some(WebSoundSet::Small(sounds)) => sounds,
            Some(WebSoundSet::Full(set)) => {
                MISSING.store(0, Ordering::Relaxed);
                crate::audio::adopt(set);
                return Ok(true);
            }
            None => return Ok(!self.cancelled()),
        };

        let mut entries = transfer::current_entries();
        entries.retain(|(key, _)| {
            key.as_str() != sounds_store::DEFS_KEY && !key.starts_with(sounds_store::PREFIX)
        });
        entries.extend(sounds.iter().cloned());
        store_and_keep(version, entries, "sounds")?;
        MISSING.store(0, Ordering::Relaxed);
        if let Some(sounds) = sounds_store::Sounds::from_entries(sounds) {
            crate::audio::adopt(sounds);
        }
        Ok(true)
    }
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
const SOUND_BATCH: usize = 50;

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
const ZIP_BYTES: u64 = 1024 * 1024;

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
const SOUND_ALONE: u64 = 512 * 1024;

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
const SMALL_LANES: usize = 4;

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
const LARGE_LANES: usize = if cfg!(feature = "mobile_ui") { 1 } else { 2 };

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
fn sound_batches(list: &[Listed]) -> Vec<&[Listed]> {
    let mut out = Vec::new();
    let (mut start, mut bytes) = (0usize, 0u64);
    for (at, (_, _, size)) in list.iter().enumerate() {
        if at > start && (at - start == SOUND_BATCH || bytes + size > ZIP_BYTES) {
            out.push(&list[start..at]);
            (start, bytes) = (at, 0);
        }
        bytes += size;
    }
    if start < list.len() {
        out.push(&list[start..]);
    }
    out
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
async fn fetch_zip(
    batch: &[Listed],
    stopped: &dyn Fn() -> bool,
) -> Result<Option<std::collections::HashMap<String, Vec<u8>>>, Failure> {
    let mut out = std::collections::HashMap::new();
    if stopped() {
        return Ok(None);
    }
    let hashes: Vec<&str> = batch.iter().map(|(_, hash, _)| hash.as_str()).collect();
    let url = format!("{OBJECT_PROXY}zip?h={}", hashes.join(","));
    let body = match crate::platform::http::get_bytes(&url, 0, &mut |_, _| !stopped()).await {
        Ok(crate::platform::http::Fetched::Body(body)) => body,
        Ok(crate::platform::http::Fetched::Cancelled) => return Ok(None),
        Err(e) => {
            log_warn!("assets", "zip batch: {e}; fetching one at a time");
            return Ok(Some(out));
        }
    };
    let entries = match zip::entries(&body) {
        Ok(entries) => entries,
        Err(e) => {
            log_warn!(
                "assets",
                "zip batch unreadable: {e}; fetching one at a time"
            );
            return Ok(Some(out));
        }
    };
    for entry in &entries {
        match zip::read(&body, entry) {
            Ok(bytes) if sha1_hex(&bytes) == entry.name => {
                out.insert(entry.name.clone(), bytes);
            }
            _ => log_warn!("assets", "zip batch: {} arrived damaged", entry.name),
        }
    }
    Ok(Some(out))
}

#[cfg(feature = "asset_download")]
pub(super) fn index_object(index: &serde_json::Value, name: &str) -> Option<(String, u64)> {
    let info = &index["objects"][name];
    let hash = info["hash"].as_str().filter(|h| h.len() >= 2)?.to_owned();
    Some((hash, info["size"].as_u64().unwrap_or(0)))
}

#[cfg(feature = "audio")]
async fn fetch_sound_defs(
    index: &serde_json::Value,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<String>, Failure> {
    let (hash, _) = index_object(index, "minecraft/sounds.json")
        .ok_or_else(|| Failure::plain(NO_SOUNDS_JSON))?;
    let Some(bytes) = get_object(&hash, cancelled).await? else {
        return Ok(None);
    };
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|e| Failure::new(SOUNDS_NOT_TEXT, e))
}

#[cfg(feature = "audio")]
fn sound_files(index: &serde_json::Value, defs: &crate::audio::defs::Defs) -> Vec<Listed> {
    defs.object_keys()
        .into_iter()
        .filter_map(|key| {
            let (hash, size) = index_object(index, &format!("{NAMESPACE_PREFIX}{key}"))?;
            Some((key, hash, size))
        })
        .collect()
}

type Listed = (String, String, u64);

fn listed_size(list: &[Listed]) -> u64 {
    list.iter().map(|(_, _, size)| size).sum()
}

fn listed_objects(
    index: &serde_json::Value,
    want: impl Fn(&str) -> bool,
) -> Result<Vec<Listed>, Failure> {
    let objects = index["objects"]
        .as_object()
        .ok_or_else(|| Failure::plain(UNREADABLE))?;
    Ok(objects
        .iter()
        .filter_map(|(name, info)| {
            let key = name.strip_prefix(NAMESPACE_PREFIX)?;
            if !want(key) {
                return None;
            }
            let key = format!("{ASSET_KEY_PREFIX}{key}");
            let hash = info["hash"].as_str().filter(|h| h.len() >= 2)?;
            Some((key, hash.to_owned(), info["size"].as_u64().unwrap_or(0)))
        })
        .collect())
}

fn expected_objects(id: &str) -> u8 {
    let mut wanted = piece::PANORAMA;
    if cfg!(feature = "full_font") {
        wanted |= piece::UNIFONT;
    }
    let held = store::index_keys(id).map_or(0, |keys| objects_hold(|key| keys.contains(key)));
    if wanted & !held == 0 { 0 } else { wanted }
}

pub(super) async fn get_object(
    hash: &str,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<Vec<u8>>, Failure> {
    let url = object_url(hash);
    let body = crate::platform::http::get_bytes(&url, 0, &mut |_, _| !cancelled())
        .await
        .map_err(|e| Failure::http(STORE_NO_ANSWER, e))?;
    let bytes = match body {
        crate::platform::http::Fetched::Body(bytes) => bytes,
        crate::platform::http::Fetched::Cancelled => return Ok(None),
    };
    let got = sha1_hex(&bytes);
    if got != hash {
        return Err(Failure::new(
            ASSET_DAMAGED,
            format!("sha1 {got}, expected {hash}"),
        ));
    }
    Ok(Some(bytes))
}

#[cfg(feature = "asset_download")]
pub(super) async fn get_whole_object(hash: &str) -> Result<Vec<u8>, Failure> {
    get_object(hash, &|| false)
        .await?
        .ok_or_else(|| Failure::plain("The download was interrupted"))
}

#[cfg(target_arch = "wasm32")]
fn store_and_keep(
    version: &str,
    entries: Vec<(String, Vec<u8>)>,
    what: &str,
) -> Result<(), Failure> {
    store::save_version(version, &pack(entries)).map_err(|e| Failure::new(CANNOT_WRITE, e))?;
    if let Err(e) = call_page("keepStoredAssets") {
        log_warn!("assets", "{e}; the {what} last until the tab closes");
    }
    Ok(())
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
type WebSoundResult = Result<Option<WebSoundSet>, Failure>;

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
enum WebSoundSet {
    Small(Vec<(String, Vec<u8>)>),
    Full(crate::audio::store::Sounds),
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
struct WebSounds {
    dl: &'static Download,
    slot: std::rc::Rc<std::cell::RefCell<WebSlot>>,
    finished: bool,
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
#[derive(Default)]
struct WebSlot {
    result: Option<WebSoundResult>,
    waker: Option<std::task::Waker>,
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
impl WebSounds {
    fn spawn(dl: &'static Download, index: serde_json::Value) -> Self {
        if !dl.sound_skip.load(Ordering::Relaxed) {
            dl.sound_active.store(true, Ordering::Relaxed);
        }
        let slot = std::rc::Rc::new(std::cell::RefCell::new(WebSlot::default()));
        let shared = slot.clone();
        let run = dl.sound_run.load(Ordering::Relaxed);
        crate::platform::executor::spawn(async move {
            let result = dl.web_sound_run(&index, run).await;
            let waker = {
                let mut slot = shared.borrow_mut();
                slot.result = Some(result);
                slot.waker.take()
            };
            if let Some(waker) = waker {
                waker.wake();
            }
        });
        WebSounds {
            dl,
            slot,
            finished: false,
        }
    }

    async fn finish(mut self) -> WebSoundResult {
        if self.slot.borrow().result.is_none() {
            self.dl.set(Stage::Sounds);
        }
        let result = std::future::poll_fn(|cx| {
            let mut slot = self.slot.borrow_mut();
            match slot.result.take() {
                Some(result) => std::task::Poll::Ready(result),
                None => {
                    slot.waker = Some(cx.waker().clone());
                    std::task::Poll::Pending
                }
            }
        })
        .await;
        self.finished = true;
        result
    }
}

#[cfg(all(feature = "audio", target_arch = "wasm32"))]
impl Drop for WebSounds {
    fn drop(&mut self) {
        if !self.finished && self.slot.borrow().result.is_none() {
            self.dl.skip_sounds();
            self.dl.sound_run.fetch_add(1, Ordering::Relaxed);
            self.dl.sound_active.store(false, Ordering::Relaxed);
        }
    }
}

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
struct SoundTask {
    dl: &'static Download,
    handle: Option<std::thread::JoinHandle<Result<bool, Failure>>>,
}

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
impl SoundTask {
    fn spawn(dl: &'static Download, meta: &serde_json::Value) -> Result<SoundTask, Failure> {
        let index = &meta["assetIndex"];
        let (Some(url), Some(id)) = (index["url"].as_str(), index["id"].as_str()) else {
            return Err(Failure::plain(NO_INDEX));
        };
        let (url, id) = (url.to_owned(), id.to_owned());
        let handle = std::thread::Builder::new()
            .name("sound-download".into())
            .spawn(move || crate::platform::executor::block_on(dl.install_sounds(&url, &id)))
            .map_err(|e| Failure::new(SOUND_FETCH, e))?;
        Ok(SoundTask {
            dl,
            handle: Some(handle),
        })
    }

    fn finish(mut self) -> Result<bool, Failure> {
        let handle = self.handle.take().expect("finished once");
        if !handle.is_finished() {
            self.dl.set(Stage::Sounds);
        }
        let result = handle
            .join()
            .unwrap_or_else(|_| Err(Failure::plain(SOUND_FETCH)));
        self.dl.settle_sounds(result)
    }
}

#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
impl Drop for SoundTask {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.dl.skip_sounds();
            let _ = handle.join();
        }
    }
}

fn pack(mut entries: Vec<(String, Vec<u8>)>) -> Vec<u8> {
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let before = entries.len();
    entries.dedup_by(|a, b| a.0 == b.0);
    debug_assert_eq!(before, entries.len(), "pack() got a duplicate archive key");

    let table: usize = entries.iter().map(|(k, _)| 8 + k.len()).sum();
    let blobs: usize = entries.iter().map(|(_, v)| v.len()).sum();
    let mut out = Vec::with_capacity(12 + table + blobs);
    out.extend_from_slice(crate::platform::assets::ARCHIVE_MAGIC);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (key, blob) in &entries {
        out.extend_from_slice(&(key.len() as u32).to_le_bytes());
        out.extend_from_slice(key.as_bytes());
        out.extend_from_slice(&(blob.len() as u32).to_le_bytes());
    }
    for (_, blob) in &entries {
        out.extend_from_slice(blob);
    }
    out
}

fn meta_blob(version: &str, index: Option<&str>) -> Vec<u8> {
    serde_json::json!({ "version": version, "index": index })
        .to_string()
        .into_bytes()
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let at = |i: usize| u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    Some((at(16), at(20)))
}

fn panorama_is_stubbed<'a>(get: impl Fn(&str) -> Option<&'a [u8]>) -> bool {
    (0..6).any(|face| {
        get(&panorama_face(face)).is_none_or(|bytes| png_size(bytes) != Some((1024, 1024)))
    })
}

fn panorama_face(face: u32) -> String {
    format!("{ASSET_KEY_PREFIX}{PANORAMA_DIR}panorama_{face}.png")
}

fn unifont_is_stubbed<'a>(get: impl Fn(&str) -> Option<&'a [u8]>) -> bool {
    match get(&format!("{ASSET_KEY_PREFIX}{UNIFONT_JSON_KEY}")) {
        Some(bytes) => {
            let json: serde_json::Value = serde_json::from_slice(bytes).unwrap_or_default();
            json["providers"]
                .as_array()
                .is_none_or(std::vec::Vec::is_empty)
        }
        None => true,
    }
}

pub(crate) const NETWORK_FAILURE: Key = Key::of("install.fail.network");
const NO_ANSWER: Key = Key::of("install.fail.no_answer");
const STORE_NO_ANSWER: Key = Key::of("install.fail.store_no_answer");
const UNREADABLE: Key = Key::of("install.fail.unreadable");
const NO_VERSION: Key = Key::of("install.fail.no_version");
const NO_INDEX: Key = Key::of("install.fail.no_index");
const NO_LINK: Key = Key::of("install.fail.no_link");
#[cfg(target_arch = "wasm32")]
const NONE_LISTED: Key = Key::of("install.fail.none_listed");
const INTERRUPTED: Key = Key::of("install.fail.interrupted");
const DOWNLOAD_DAMAGED: Key = Key::of("install.fail.download_damaged");
const ASSET_DAMAGED: Key = Key::of("install.fail.asset_damaged");
const JAR_UNREADABLE: Key = Key::of("install.fail.jar_unreadable");
const CANNOT_WRITE: Key = Key::of("install.fail.cannot_write");
#[cfg(feature = "audio")]
const NO_SOUNDS_JSON: Key = Key::of("install.fail.no_sounds_json");
#[cfg(feature = "audio")]
const SOUNDS_NOT_TEXT: Key = Key::of("install.fail.sounds_not_text");
#[cfg(feature = "audio")]
const SOUNDS_PARSE: Key = Key::of("install.fail.sounds_parse");
#[cfg(all(feature = "audio", target_arch = "wasm32"))]
const SOUNDS_NOT_KEPT: Key = Key::of("install.fail.sounds_not_kept");
#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
const SOUND_FETCH: Key = Key::of("install.fail.sound_fetch");
#[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
const SOUND_DAMAGED: Key = Key::of("install.fail.sound_damaged");

pub(super) trait Phrase {
    fn split(self) -> (&'static str, Key);
}

impl Phrase for &'static str {
    fn split(self) -> (&'static str, Key) {
        (self, Key::NONE)
    }
}

impl Phrase for Key {
    fn split(self) -> (&'static str, Key) {
        (self.english(), self)
    }
}

impl Phrase for (&'static str, Key) {
    fn split(self) -> (&'static str, Key) {
        self
    }
}

pub(super) struct Failure {
    pub(super) short: &'static str,
    pub(super) key: Key,
    pub(super) detail: String,
}

impl Failure {
    pub(super) fn new(short: impl Phrase, detail: impl std::fmt::Display) -> Failure {
        let (short, key) = short.split();
        Failure {
            short,
            key,
            detail: detail.to_string(),
        }
    }

    pub(super) fn http(short: impl Phrase, e: crate::platform::http::HttpError) -> Failure {
        if e.network {
            Failure::new(NETWORK_FAILURE, e)
        } else {
            Failure::new(short, e)
        }
    }

    fn phrase(&self) -> (&'static str, Key) {
        (self.short, self.key)
    }

    pub(super) fn plain(short: impl Phrase) -> Failure {
        let (short, key) = short.split();
        Failure {
            short,
            key,
            detail: short.to_string(),
        }
    }
}

pub(super) async fn get_json(url: &str) -> Result<serde_json::Value, Failure> {
    let text = match crate::platform::http::get_string(url).await {
        Ok(text) => Ok(text),
        Err(e) => match fallback_url(url) {
            Some(proxied) => {
                log_warn!("assets", "{url}: {e}; retrying through the proxy");
                crate::platform::http::get_string(&proxied).await
            }
            None => Err(e),
        },
    }
    .map_err(|e| Failure::http(NO_ANSWER, e))?;
    serde_json::from_str(&text).map_err(|e| Failure::new(UNREADABLE, e))
}

#[cfg(target_arch = "wasm32")]
fn fallback_url(url: &str) -> Option<String> {
    Some(format!("{OBJECT_PROXY}{url}"))
}

#[cfg(not(target_arch = "wasm32"))]
fn fallback_url(_: &str) -> Option<String> {
    None
}

async fn version_meta(version: &str) -> Result<serde_json::Value, Failure> {
    let manifest = get_json(VERSION_MANIFEST).await?;
    let url = pick_version(&manifest, version)?;
    get_json(&url).await
}

fn index_url(meta: &serde_json::Value) -> Result<&str, Failure> {
    meta["assetIndex"]["url"]
        .as_str()
        .ok_or_else(|| Failure::plain(NO_INDEX))
}

#[cfg(any(feature = "asset_download", target_arch = "wasm32"))]
pub(super) async fn asset_index(version: &str) -> Result<serde_json::Value, Failure> {
    let meta = version_meta(version).await?;
    get_json(index_url(&meta)?).await
}

fn client_jar(meta: &serde_json::Value) -> Result<(&str, &str, u64), Failure> {
    let client = &meta["downloads"]["client"];
    let url = client["url"]
        .as_str()
        .ok_or_else(|| Failure::plain(NO_LINK))?;
    Ok((
        url,
        client["sha1"].as_str().unwrap_or(""),
        client["size"].as_u64().unwrap_or(0),
    ))
}

fn pick_version(manifest: &serde_json::Value, version: &str) -> Result<String, Failure> {
    manifest["versions"]
        .as_array()
        .ok_or_else(|| Failure::plain(UNREADABLE))?
        .iter()
        .find(|v| v["id"].as_str() == Some(version))
        .and_then(|v| v["url"].as_str())
        .map(str::to_string)
        .ok_or_else(|| Failure::new(NO_VERSION, format!("the manifest lists no {version}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(key: &str) -> bool {
        part(key).is_some()
    }

    #[test]
    fn the_world_generator_data_is_the_singleplayer_part() {
        for key in [
            "data/minecraft/worldgen/density_function/overworld/base_3d_noise.json",
            "data/minecraft/worldgen/noise/temperature.json",
            "data/minecraft/worldgen/noise_settings/overworld.json",
            "data/minecraft/structure/village/plains/houses/plains_small_house_1.nbt",
        ] {
            assert_eq!(part(key), Some(Part::Singleplayer), "{key}");
        }
        assert_eq!(
            part("data/minecraft/worldgen/biome/plains.json"),
            Some(Part::Base)
        );
        assert_eq!(
            part("data/minecraft/worldgen/placed_feature/ore_iron.json"),
            None
        );
    }

    #[test]
    fn every_heading_names_a_part() {
        for line in KEEP_LIST.lines().map(str::trim) {
            if let Some(heading) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                assert!(Part::named(heading).is_some(), "{line}");
            }
        }
    }

    #[test]
    fn a_key_is_the_jar_path_verbatim() {
        for name in [
            "assets/minecraft/blockstates/stone.json",
            "assets/minecraft/textures/block/dirt.png",
            "data/minecraft/timeline/day.json",
            "data/minecraft/worldgen/biome/plains.json",
        ] {
            assert_eq!(jar_key(name).as_deref(), Some(name));
        }
    }

    #[test]
    fn nothing_else_in_the_jar_has_a_key() {
        for name in [
            "net/minecraft/client/Minecraft.class",
            "META-INF/MANIFEST.MF",
            "assets/realms/lang/en_us.json",
            "assets/.mcassetsroot",
            "data/realms/whatever.json",
            "version.json",
        ] {
            assert_eq!(jar_key(name), None, "{name}");
        }
    }

    #[test]
    fn a_rule_selects_out_of_one_namespace_only() {
        assert!(kept("data/minecraft/dimension_type/overworld.json"));
        assert!(!kept("assets/minecraft/dimension_type/overworld.json"));
        assert!(kept("assets/minecraft/blockstates/stone.json"));
        assert!(!kept("data/minecraft/blockstates/stone.json"));
        assert!(!kept("blockstates/stone.json"));
    }

    #[test]
    fn a_directory_rule_stops_at_a_slash() {
        assert!(kept("assets/minecraft/textures/block/stone.png"));
        assert!(!kept("assets/minecraft/textures_extra/block/stone.png"));
        assert!(!kept("data/minecraft/timeline_extra/day.json"));
        assert!(!kept("assets/minecraft/shaders/core/gui.fsh"));
    }

    #[test]
    fn only_the_one_language_file_is_kept() {
        assert!(kept("assets/minecraft/lang/en_us.json"));
        assert!(!kept("assets/minecraft/lang/fr_fr.json"));
        assert!(!kept("assets/minecraft/lang/deprecated.json"));
    }
}
