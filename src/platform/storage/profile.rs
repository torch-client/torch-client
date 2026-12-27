use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde_json::{Map, Value};

pub(crate) type Sections = BTreeMap<String, String>;

const FOLDER: &str = "profiles/";
const MOD_DATA: &str = "mod-data/";

struct State {
    name: Option<String>,
    sections: Sections,
    unsaved: BTreeMap<String, Option<String>>,
    read_only: bool,
    #[cfg(not(target_arch = "wasm32"))]
    lock: Option<std::fs::File>,
}

static STATE: Mutex<State> = Mutex::new(State {
    name: None,
    sections: BTreeMap::new(),
    unsaved: BTreeMap::new(),
    read_only: false,
    #[cfg(not(target_arch = "wasm32"))]
    lock: None,
});

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn fixed() -> impl Iterator<Item = &'static str> {
    [
        super::MODULES.0,
        super::CLICKGUI.0,
        #[cfg(feature = "hud_editor")]
        super::HUD.0,
    ]
    .into_iter()
}

fn is_section(doc: &str) -> bool {
    doc.starts_with(MOD_DATA) || fixed().any(|f| f == doc)
}

fn is_setting(doc: &str) -> bool {
    [
        super::OPTIONS.0,
        super::KEYBINDS.0,
        #[cfg(feature = "gamepad")]
        super::GAMEPAD.0,
        #[cfg(feature = "shader_support")]
        super::SHADER_PACK.0,
        #[cfg(resource_packs)]
        super::RESOURCE_PACKS.0,
        #[cfg(lua_mods)]
        super::MODS_DISABLED.0,
        #[cfg(feature = "asset_download")]
        super::LANGUAGE.0,
    ]
    .contains(&doc)
}

pub(super) fn load(doc: &str) -> Option<Option<String>> {
    let s = state();
    if s.name.is_some() && is_section(doc) {
        return Some(s.sections.get(doc).cloned());
    }
    s.unsaved.get(doc).cloned()
}

pub(super) fn store(doc: &str, value: Option<&str>) -> bool {
    let mut s = state();
    if s.name.is_some() && is_section(doc) {
        match value {
            Some(v) => s.sections.insert(doc.to_owned(), v.to_owned()),
            None => s.sections.remove(doc),
        };
        if !s.read_only
            && let Err(e) = write(s.name.as_deref(), &s.sections)
        {
            crate::log_warn!("storage", "could not save the profile: {e}");
        }
        return true;
    }
    if s.read_only && (is_section(doc) || is_setting(doc)) {
        s.unsaved.insert(doc.to_owned(), value.map(str::to_owned));
        return true;
    }
    false
}

pub(crate) fn active() -> Option<String> {
    state().name.clone()
}

pub(crate) fn read_only() -> bool {
    state().read_only
}

pub(crate) fn open(name: Option<&str>) {
    let mut s = state();
    #[cfg(not(target_arch = "wasm32"))]
    {
        s.lock = None;
        s.lock = claim(name);
        s.read_only = s.lock.is_none();
    }
    s.unsaved.clear();
    s.sections = if name.is_some() {
        read(name)
    } else {
        Sections::new()
    };
    s.name = name.map(str::to_owned);
}

#[cfg(self_update)]
pub(crate) fn release() {
    state().lock = None;
}

pub(crate) fn capture() -> Sections {
    let s = state();
    if s.name.is_some() {
        return s.sections.clone();
    }
    let mut all = read(None);
    for (doc, value) in s.unsaved.iter().filter(|(doc, _)| is_section(doc)) {
        match value {
            Some(v) => all.insert(doc.clone(), v.clone()),
            None => all.remove(doc),
        };
    }
    all
}

pub(crate) fn replace(sections: Sections) -> Result<(), String> {
    let mut s = state();
    if s.name.is_none() && s.read_only {
        let mut unsaved: BTreeMap<_, _> = read(None).into_keys().map(|doc| (doc, None)).collect();
        unsaved.extend(sections.into_iter().map(|(doc, v)| (doc, Some(v))));
        s.unsaved.retain(|doc, _| !is_section(doc));
        s.unsaved.append(&mut unsaved);
        return Ok(());
    }
    let written = if s.read_only {
        Ok(())
    } else {
        write(s.name.as_deref(), &sections)
    };
    if s.name.is_some() {
        s.sections = sections;
    }
    written
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

fn file(name: &str) -> String {
    format!("{FOLDER}{name}.json")
}

pub(crate) fn list() -> Vec<String> {
    let mut names = json_files(FOLDER);
    names.sort_by_key(|n| n.to_lowercase());
    names
}

pub(crate) fn read(name: Option<&str>) -> Sections {
    let Some(name) = name else {
        let mods = json_files(MOD_DATA)
            .into_iter()
            .map(|id| format!("{MOD_DATA}{id}.json"));
        return fixed()
            .map(str::to_owned)
            .chain(mods)
            .filter_map(|doc| raw::get(&doc).map(|text| (doc, text)))
            .collect();
    };
    let root = raw::get(&file(name))
        .and_then(|text| serde_json::from_str::<Map<String, Value>>(&text).ok());
    root.unwrap_or_default()
        .into_iter()
        .filter(|(doc, _)| is_section(doc))
        .map(|(doc, value)| (doc, value.to_string()))
        .collect()
}

pub(crate) fn write(name: Option<&str>, sections: &Sections) -> Result<(), String> {
    if let Some(name) = name {
        let root: Map<String, Value> = sections
            .iter()
            .filter_map(|(doc, text)| Some((doc.clone(), serde_json::from_str(text).ok()?)))
            .collect();
        return raw::set(&file(name), &Value::Object(root).to_string());
    }
    for doc in read(None)
        .into_keys()
        .filter(|doc| !sections.contains_key(doc))
    {
        raw::remove(&doc)?;
    }
    sections
        .iter()
        .try_for_each(|(doc, text)| raw::set(doc, text))
}

pub(crate) fn delete(name: &str) -> Result<(), String> {
    raw::remove(&file(name))?;
    #[cfg(not(target_arch = "wasm32"))]
    let _ = std::fs::remove_file(lock_path(Some(name)));
    Ok(())
}

pub(crate) fn rename(old: &str, new: &str) -> Result<(), String> {
    raw::rename(&file(old), &file(new))?;
    let mut s = state();
    if s.name.as_deref() == Some(old) {
        s.name = Some(new.to_owned());
        #[cfg(not(target_arch = "wasm32"))]
        if !same(old, new) {
            s.lock = claim(Some(new));
            s.read_only = s.lock.is_none();
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    if !same(old, new) {
        let _ = std::fs::remove_file(lock_path(Some(old)));
    }
    Ok(())
}

pub(crate) fn exclusively<R>(name: Option<&str>, f: impl FnOnce() -> R) -> Option<R> {
    let mine = {
        let s = state();
        (s.name.as_deref() == name).then_some(s.read_only)
    };
    if let Some(read_only) = mine {
        return (!read_only).then(f);
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _lock = claim(name)?;
    Some(f())
}

#[cfg(not(target_arch = "wasm32"))]
fn lock_path(name: Option<&str>) -> std::path::PathBuf {
    let name = name.unwrap_or("default").to_lowercase();
    super::dir()
        .join(FOLDER)
        .join(".locks")
        .join(format!("{name}.lock"))
}

#[cfg(not(target_arch = "wasm32"))]
fn claim(name: Option<&str>) -> Option<std::fs::File> {
    let path = lock_path(name);
    let _ = std::fs::create_dir_all(path.parent()?);
    crate::diag::session_log::claim(&path)
}

fn json_files(folder: &str) -> Vec<String> {
    raw::list(folder)
        .iter()
        .filter_map(|n| n.strip_suffix(".json"))
        .map(str::to_owned)
        .collect()
}

#[cfg(target_arch = "wasm32")]
mod raw {
    use super::super::named;
    pub(super) use named::{get, set};

    pub(super) fn remove(doc: &str) -> Result<(), String> {
        named::remove(doc);
        Ok(())
    }

    pub(super) fn rename(from: &str, to: &str) -> Result<(), String> {
        let text = get(from).ok_or("it is not stored")?;
        set(to, &text)?;
        remove(from)
    }

    pub(super) fn list(folder: &str) -> Vec<String> {
        named::list(folder)
            .into_iter()
            .filter(|n| !n.contains('/'))
            .collect()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod raw {
    use super::super::{dir, write_file};

    pub(super) fn get(doc: &str) -> Option<String> {
        std::fs::read_to_string(dir().join(doc)).ok()
    }

    pub(super) fn set(doc: &str, text: &str) -> Result<(), String> {
        write_file(&dir().join(doc), text).map_err(|e| format!("{doc}: {e}"))
    }

    pub(super) fn remove(doc: &str) -> Result<(), String> {
        match std::fs::remove_file(dir().join(doc)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{doc}: {e}")),
            _ => Ok(()),
        }
    }

    pub(super) fn rename(from: &str, to: &str) -> Result<(), String> {
        std::fs::rename(dir().join(from), dir().join(to)).map_err(|e| format!("{from}: {e}"))
    }

    pub(super) fn list(folder: &str) -> Vec<String> {
        let entries = std::fs::read_dir(dir().join(folder))
            .into_iter()
            .flatten()
            .flatten();
        entries
            .filter(|e| e.path().is_file())
            .filter_map(|e| e.file_name().into_string().ok())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_holds_modules_look_and_mods_only() {
        assert!(is_section("modules.json"));
        assert!(is_section("clickgui.json"));
        assert!(is_section("mod-data/worldmap.json"));
        assert!(!is_section("options.json"));
        assert!(is_setting("options.json"));
        for kept in [
            "accounts.json",
            ".logins.json",
            "servers.json",
            "friends.json",
        ] {
            assert!(!is_section(kept) && !is_setting(kept), "{kept}");
        }
    }
}
