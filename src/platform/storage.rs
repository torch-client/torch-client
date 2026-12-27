#[cfg(feature = "click_gui")]
pub(crate) mod profile;

pub(crate) struct Slot(pub &'static str);

macro_rules! slots {
    ($($(#[doc = $doc:literal])* $(#[cfg($cfg:meta)])? $name:ident = $file:literal;)*) => {
        $(
            $(#[doc = $doc])*
            $(#[cfg($cfg)])?
            pub(crate) const $name: Slot = Slot($file);
        )*

        #[cfg(not(target_arch = "wasm32"))]
        pub(crate) const ALL: &[Slot] = &[$($(#[cfg($cfg)])? $name,)*];
    };
}

slots! {
    SERVERS = "servers.json";
    OPTIONS = "options.json";
    KEYBINDS = "keybinds.json";
    HOTBARS = "hotbar.json";
    #[cfg(feature = "gamepad")]
    GAMEPAD = "gamepad.json";
    MODULES = "modules.json";
    FRIENDS = "friends.json";
    #[cfg(feature = "click_gui")]
    LOGINS = ".logins.json";
    #[cfg(seed_lod)]
    WORLD_SEEDS = "world_seeds.json";
    #[cfg(feature = "click_gui")]
    ACTIVE_PROFILE = "active_profile.txt";
    #[cfg(feature = "click_gui")]
    CLICKGUI = "clickgui.json";
    #[cfg(any(feature = "eagler", target_arch = "wasm32"))]
    PROXY = "proxy.txt";
    PROFILE = "profile.json";
    ACCOUNTS = "accounts.json";
    COMMAND_HISTORY = "command_history.txt";
    #[cfg(eagler_skins)]
    SKINS = "skins.json";
    #[cfg(feature = "hud_editor")]
    HUD = "hud.json";
    #[cfg(feature = "tutorial")]
    TUTORIAL = "tutorial.txt";
    #[cfg(feature = "mobile_ui")]
    TOUCH_CHOICE = "touch_choice.txt";
    #[cfg(resource_packs)]
    RESOURCE_PACKS = "resourcepacks.json";
    #[cfg(explore_modrinth)]
    MODRINTH_PACKS = "modrinth_packs.json";
    #[cfg(feature = "shader_support")]
    SHADER_PACK = "shaderpack.txt";
    #[cfg(all(feature = "audio", not(target_arch = "wasm32")))]
    SOUNDS_SKIPPED = "sounds_skipped.txt";
    #[cfg(all(feature = "audio", target_arch = "wasm32"))]
    SOUNDS_FAILED = "sounds_failed.txt";
    #[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
    IMPORT_PROMPT = "import_prompt.txt";
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    UPDATE_CHECK = "update_check.json";
    #[cfg(all(feature = "update_checker", not(target_arch = "wasm32")))]
    UPDATE_CONSENT = "update_consent.txt";
    #[cfg(lua_mods)]
    MODS_DISABLED = "mods_disabled.json";
    #[cfg(lua_mods)]
    MODS_LOOKUP = "mods_lookup.json";
    #[cfg(lua_mods)]
    MODS_FILES = "mods_files.json";
    #[cfg(lua_mods)]
    MODS_PACKETS = "mods_packets.json";
    #[cfg(lua_mods)]
    MODS_LARGE_FILES = "mods_large_files.json";
    #[cfg(lua_mods)]
    MODS_WEB = "mods_web.json";
    #[cfg(lua_mods)]
    MODS_ONLINE = "mods_online.json";
    #[cfg(feature = "asset_download")]
    LANGUAGE = "language.txt";
    #[cfg(feature = "asset_download")]
    LANGUAGE_LIST = "language_list.txt";
    #[cfg(feature = "seed_cracker")]
    SEED_CRACKER_CACHE = ".seedcracker_cache";
    #[cfg(all(feature = "mobile_ui", feature = "asset_download"))]
    BEDROCK_TOUCH = ".bedrock_touch";
}

impl Slot {
    pub(crate) fn load(&self) -> Option<String> {
        #[cfg(feature = "click_gui")]
        if let Some(answer) = profile::load(self.0) {
            return answer;
        }
        #[cfg(target_arch = "wasm32")]
        {
            if self.in_memory() {
                return web::MEMORY.lock().get(self.0).cloned();
            }
            return web::get(&self.web_key());
        }
        #[cfg(not(target_arch = "wasm32"))]
        std::fs::read_to_string(self.path()).ok()
    }

    pub(crate) fn store(&self, value: &str) {
        #[cfg(feature = "click_gui")]
        if profile::store(self.0, Some(value)) {
            return;
        }
        #[cfg(target_arch = "wasm32")]
        {
            if self.in_memory() {
                web::MEMORY.lock().insert(self.0, value.to_owned());
                return;
            }
            web::set(&self.web_key(), value);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Err(e) = write_file(&self.path(), value) {
            crate::log_warn!(
                "storage",
                "could not save {}: {e}. The change is only in memory and will be lost when this \
                 client exits.",
                self.0
            );
        }
    }

    #[cfg(lua_mods)]
    pub(crate) fn remove(&self) -> std::io::Result<()> {
        if profile::store(self.0, None) {
            return Ok(());
        }
        #[cfg(target_arch = "wasm32")]
        {
            if self.in_memory() {
                web::MEMORY.lock().remove(self.0);
            } else {
                web::remove(&self.web_key());
            }
            return Ok(());
        }
        #[cfg(not(target_arch = "wasm32"))]
        match std::fs::remove_file(self.path()) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn path(&self) -> std::path::PathBuf {
        #[cfg(target_os = "android")]
        if self.is_private() {
            return android_private_dir().join(self.0);
        }
        dir().join(self.0)
    }

    #[cfg(target_os = "android")]
    fn is_private(&self) -> bool {
        ANDROID_PRIVATE.iter().any(|slot| slot.0 == self.0)
    }

    #[cfg(target_arch = "wasm32")]
    fn web_key(&self) -> String {
        format!("torch-client/{}", self.0)
    }

    #[cfg(target_arch = "wasm32")]
    fn in_memory(&self) -> bool {
        #[cfg(resource_packs)]
        if self.0 == RESOURCE_PACKS.0 {
            return true;
        }
        #[cfg(explore_modrinth)]
        if self.0 == MODRINTH_PACKS.0 {
            return true;
        }
        #[cfg(feature = "shader_support")]
        if self.0 == SHADER_PACK.0 {
            return true;
        }
        false
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_through(
    temp: &std::path::Path,
    path: &std::path::Path,
    text: &str,
) -> std::io::Result<()> {
    std::fs::write(temp, text)?;
    std::fs::rename(temp, path).inspect_err(|_| {
        let _ = std::fs::remove_file(temp);
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn write_file(path: &std::path::Path, value: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&temp, value)
        .and_then(|()| std::fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn dir() -> std::path::PathBuf {
    match std::env::var_os("MC_CLIENT_CONFIG_DIR") {
        Some(p) => std::path::PathBuf::from(p),
        None => default_dir(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn logs_dir() -> std::path::PathBuf {
    dir().join("logs")
}

#[cfg(target_os = "windows")]
pub(crate) const WINDOWS_FOLDER: &str = "torch-client";

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "windows")))]
fn default_dir() -> std::path::PathBuf {
    #[cfg(target_os = "linux")]
    if let Some(base) = xdg_config_home().filter(|p| p.is_dir()) {
        return base.join("torch-client");
    }
    #[cfg(target_os = "macos")]
    if let Some(base) = macos_library("Application Support") {
        return base.join("torch-client");
    }
    std::path::PathBuf::from("/tmp/torch-client")
}

#[cfg(target_os = "macos")]
pub(crate) fn macos_library(sub: &str) -> Option<std::path::PathBuf> {
    std::env::var_os("HOME")
        .map(std::path::PathBuf::from)
        .filter(|h| h.is_absolute())
        .map(|h| h.join("Library").join(sub))
}

#[cfg(target_os = "linux")]
fn xdg_config_home() -> Option<std::path::PathBuf> {
    xdg_base("XDG_CONFIG_HOME", ".config")
}

#[cfg(target_os = "linux")]
pub(crate) fn xdg_cache_home() -> Option<std::path::PathBuf> {
    xdg_base("XDG_CACHE_HOME", ".cache")
}

#[cfg(target_os = "linux")]
fn xdg_base(var: &str, under_home: &str) -> Option<std::path::PathBuf> {
    let absolute = |p: std::path::PathBuf| Some(p).filter(|p| p.is_absolute());
    std::env::var_os(var)
        .map(std::path::PathBuf::from)
        .and_then(absolute)
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|h| std::path::PathBuf::from(h).join(under_home))
                .and_then(absolute)
        })
}

#[cfg(target_os = "windows")]
fn default_dir() -> std::path::PathBuf {
    match std::env::var_os("LOCALAPPDATA").filter(|p| !p.is_empty()) {
        Some(local) => std::path::PathBuf::from(local)
            .join(WINDOWS_FOLDER)
            .join("config"),
        None => std::env::temp_dir().join(WINDOWS_FOLDER).join("config"),
    }
}

#[cfg(target_os = "android")]
fn default_dir() -> std::path::PathBuf {
    bevy::android::ANDROID_APP
        .get()
        .and_then(|app| app.external_data_path())
        .unwrap_or_else(android_private_dir)
}

#[cfg(target_os = "android")]
const ANDROID_PRIVATE: &[Slot] = &[ACCOUNTS, PROFILE];

#[cfg(target_os = "android")]
pub(crate) const ANDROID_PICKED: &str = "picked";

#[cfg(target_os = "android")]
pub(crate) fn android_private_dir() -> std::path::PathBuf {
    if let Some(p) = std::env::var_os("MC_CLIENT_CONFIG_DIR") {
        return std::path::PathBuf::from(p);
    }
    bevy::android::ANDROID_APP
        .get()
        .and_then(|app| app.internal_data_path())
        .unwrap_or_else(std::env::temp_dir)
}

#[cfg(target_os = "android")]
pub(crate) fn android_move_to_public() {
    use std::path::Path;

    if std::env::var_os("MC_CLIENT_CONFIG_DIR").is_some() {
        return;
    }
    let private = android_private_dir();
    let public = dir();
    if public == private {
        crate::log_warn!(
            "storage",
            "no external files directory; everything stays in {}",
            private.display()
        );
        return;
    }
    let Ok(entries) = std::fs::read_dir(&private) else {
        return;
    };
    let stays = |name: &str| {
        (name == "assets" && std::env::var_os("MC_ASSET_DIR").is_some())
            || name == ANDROID_PICKED
            || ANDROID_PRIVATE.iter().any(|slot| {
                Path::new(slot.0)
                    .file_stem()
                    .is_some_and(|stem| Path::new(name).file_stem() == Some(stem))
            })
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        if stays(name_str) {
            continue;
        }
        let from = entry.path();
        let to = public.join(&name);
        if to.exists() {
            crate::log_warn!(
                "storage",
                "{} is in both directories; the private copy stays",
                name_str
            );
            continue;
        }
        if let Err(e) = std::fs::create_dir_all(&public).and_then(|()| move_tree(&from, &to)) {
            crate::log_warn!(
                "storage",
                "could not move {} to {}: {e}",
                from.display(),
                to.display()
            );
        } else {
            crate::log_info!("storage", "moved {} to {}", name_str, to.display());
        }
    }
}

#[cfg(target_os = "android")]
fn move_tree(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fn copy(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
        if std::fs::symlink_metadata(from)?.is_dir() {
            std::fs::create_dir_all(to)?;
            for entry in std::fs::read_dir(from)? {
                let entry = entry?;
                copy(&entry.path(), &to.join(entry.file_name()))?;
            }
            Ok(())
        } else {
            std::fs::copy(from, to)?;
            if let Ok(modified) = std::fs::metadata(from).and_then(|m| m.modified()) {
                let _ = std::fs::File::options()
                    .write(true)
                    .open(to)
                    .and_then(|f| f.set_modified(modified));
            }
            Ok(())
        }
    }
    let is_dir = std::fs::symlink_metadata(from)?.is_dir();
    if let Err(e) = copy(from, to) {
        let _ = if is_dir {
            std::fs::remove_dir_all(to)
        } else {
            std::fs::remove_file(to)
        };
        return Err(e);
    }
    if is_dir {
        std::fs::remove_dir_all(from)
    } else {
        std::fs::remove_file(from)
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    pub(super) static MEMORY: parking_lot::Mutex<std::collections::BTreeMap<&'static str, String>> =
        parking_lot::Mutex::new(std::collections::BTreeMap::new());

    pub(super) fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub(super) fn get(key: &str) -> Option<String> {
        storage()?.get_item(key).ok()?
    }

    pub(super) fn set(key: &str, value: &str) {
        if let Some(storage) = storage() {
            let _ = storage.set_item(key, value);
        }
    }

    #[cfg(any(feature = "click_gui", singleplayer))]
    pub(super) fn remove(key: &str) {
        if let Some(storage) = storage() {
            let _ = storage.remove_item(key);
        }
    }

    #[cfg(feature = "asset_download")]
    pub(super) fn all(prefix: &str) -> Vec<(String, String)> {
        let Some(storage) = storage() else {
            return Vec::new();
        };
        let len = storage.length().unwrap_or(0);
        (0..len)
            .filter_map(|i| storage.key(i).ok().flatten())
            .filter_map(|key| {
                let name = key.strip_prefix(prefix)?.to_owned();
                let value = storage.get_item(&key).ok().flatten()?;
                Some((name, value))
            })
            .collect()
    }
}

#[cfg(all(target_arch = "wasm32", any(feature = "click_gui", singleplayer)))]
pub(crate) mod named {
    fn key(name: &str) -> String {
        format!("{}{name}", super::Slot("").web_key())
    }

    pub(crate) fn get(name: &str) -> Option<String> {
        super::web::get(&key(name))
    }

    pub(crate) fn set(name: &str, value: &str) -> Result<(), String> {
        let storage = super::web::storage().ok_or("this page cannot keep site data")?;
        storage
            .set_item(&key(name), value)
            .map_err(|e| crate::platform::describe_js(&e))
    }

    pub(crate) fn remove(name: &str) {
        super::web::remove(&key(name));
    }

    pub(crate) fn list(prefix: &str) -> Vec<String> {
        let Some(storage) = super::web::storage() else {
            return Vec::new();
        };
        let full = key(prefix);
        let len = storage.length().unwrap_or(0);
        (0..len)
            .filter_map(|i| storage.key(i).ok().flatten())
            .filter_map(|k| k.strip_prefix(&full).map(str::to_owned))
            .collect()
    }
}

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub(crate) fn export() -> Vec<(String, String)> {
    let prefix = Slot("").web_key();
    let mut docs: Vec<_> = web::all(&prefix)
        .into_iter()
        .filter(|(name, _)| !name.starts_with("mod-data/"))
        .collect();
    docs.sort_by(|a, b| a.0.cmp(&b.0));
    docs
}
