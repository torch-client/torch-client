use std::collections::BTreeSet;
use std::sync::{Mutex, PoisonError};

use serde_json::Value;
use wasm_bindgen::JsValue;

use super::super::js;
use super::{
    K_NAME, WORLD_FILE, WorldSettings, WorldSummary, available_or_fallback, check_folder, compare,
    edited, new_summary, parse, write_fields,
};
use crate::platform::describe_js;
use crate::platform::storage::named;

const SAVES: &str = "saves/";
const OPFS_ROOT: &str = "torch-world";
const OPFS_SAVES: &str = "saves";

fn document(folder: &str) -> String {
    format!("{SAVES}{folder}/{WORLD_FILE}")
}

pub(crate) fn scan() -> Vec<WorldSummary> {
    let suffix = format!("/{WORLD_FILE}");
    let mut worlds = Vec::new();
    for name in named::list(SAVES) {
        let Some(folder) = name
            .strip_suffix(&suffix)
            .filter(|f| check_folder(f).is_ok())
        else {
            continue;
        };
        match read(folder) {
            Ok(summary) => worlds.push(summary),
            Err(e) => crate::log_warn!("worlds", "skipping {folder}: {e}"),
        }
    }
    worlds.sort_by(compare);
    worlds
}

pub(crate) fn read(folder: &str) -> Result<WorldSummary, String> {
    check_folder(folder)?;
    let text = named::get(&document(folder))
        .ok_or_else(|| format!("could not read {WORLD_FILE}: it is not stored"))?;
    let mut summary = parse(folder, &text)?;
    summary.locked = is_held(folder);
    Ok(summary)
}

fn edit_world_json(
    folder: &str,
    must_exist: bool,
    edit: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Result<(), String> {
    let name = document(folder);
    let existing =
        named::get(&name).ok_or_else(|| format!("could not read {WORLD_FILE}: it is not stored"));
    let text = edited(existing, must_exist, edit)?;
    named::set(&name, &text).map_err(|e| format!("could not write {WORLD_FILE}: {e}"))
}

pub(crate) fn available_folder(name: &str) -> String {
    available_or_fallback(name, &|candidate| {
        Ok(named::get(&document(candidate)).is_none())
    })
}

pub(crate) fn create(settings: &WorldSettings, folder_base: &str) -> Result<WorldSummary, String> {
    let summary = new_summary(available_folder(folder_base), settings);
    edit_world_json(&summary.folder, false, |map| write_fields(map, &summary))?;
    Ok(summary)
}

pub(crate) fn save(summary: &WorldSummary) -> Result<(), String> {
    check_folder(&summary.folder)?;
    if named::get(&document(&summary.folder)).is_none() {
        return Err("The world folder no longer exists.".to_string());
    }
    edit_world_json(&summary.folder, false, |map| write_fields(map, summary))
}

pub(crate) fn rename(folder: &str, new_name: &str) -> Result<(), String> {
    let _lock = SessionLock::take(folder)?;
    edit_world_json(folder, true, |map| {
        map.insert(K_NAME.into(), Value::String(new_name.to_string()));
    })
}

pub(crate) fn delete(folder: &str) -> Result<(), String> {
    if super::super::backend::is_local() {
        return Err(crate::lang::tr!("singleplayer.busy").to_owned());
    }
    let lock = SessionLock::take(folder)?;
    named::remove(&document(folder));
    drop(lock);
    let folder = folder.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        match remove_blocks(&folder).await {
            Ok(()) => crate::log_info!("worlds", "deleted the blocks of {folder}"),
            Err(e) => crate::log_warn!("worlds", "could not delete the blocks of {folder}: {e}"),
        }
    });
    Ok(())
}

async fn remove_blocks(folder: &str) -> Result<(), String> {
    match remove_entry(folder).await {
        Ok(()) => Ok(()),
        Err(e) if js::is_not_found(&e) => Ok(()),
        Err(e) => Err(describe_js(&e)),
    }
}

async fn saves_handle() -> Result<JsValue, JsValue> {
    let navigator = js::get(&js::global(), "navigator")?;
    let storage = js::get(&navigator, "storage")?;
    let root = js::call(&storage, "getDirectory", &[]).await?;
    let top = js::call(
        &root,
        "getDirectoryHandle",
        &[&JsValue::from_str(OPFS_ROOT)],
    )
    .await?;
    js::call(
        &top,
        "getDirectoryHandle",
        &[&JsValue::from_str(OPFS_SAVES)],
    )
    .await
}

pub(super) fn start_measure(folder: String) {
    wasm_bindgen_futures::spawn_local(async move {
        let document = named::get(&document(&folder)).map_or(0, |text| text.len() as u64);
        match blocks_size(&folder).await {
            Ok(bytes) => super::set_measured(&folder, bytes + document),
            Err(e) if js::is_not_found(&e) => super::set_measured(&folder, document),
            Err(e) => crate::log_warn!("worlds", "could not measure {folder}: {}", describe_js(&e)),
        }
    });
}

async fn blocks_size(folder: &str) -> Result<u64, JsValue> {
    let saves = saves_handle().await?;
    let world = js::call(&saves, "getDirectoryHandle", &[&JsValue::from_str(folder)]).await?;
    let mut total = 0.0;
    let mut pending = vec![world];
    while let Some(dir) = pending.pop() {
        let entries = js::call(&dir, "values", &[]).await?;
        loop {
            let step = js::call(&entries, "next", &[]).await?;
            if js::get(&step, "done")?.as_bool() == Some(true) {
                break;
            }
            let entry = js::get(&step, "value")?;
            if js::get(&entry, "kind")?.as_string().as_deref() == Some("directory") {
                pending.push(entry);
            } else {
                let file = js::call(&entry, "getFile", &[]).await?;
                total += js::get(&file, "size")?.as_f64().unwrap_or(0.0);
            }
        }
    }
    Ok(total as u64)
}

async fn remove_entry(folder: &str) -> Result<(), JsValue> {
    let saves = saves_handle().await?;
    let options: JsValue = js_sys::Object::new().into();
    js_sys::Reflect::set(&options, &JsValue::from_str("recursive"), &JsValue::TRUE)?;
    js::call(
        &saves,
        "removeEntry",
        &[&JsValue::from_str(folder), &options],
    )
    .await?;
    Ok(())
}

pub(crate) fn reset_icon(_folder: &str) -> Result<(), String> {
    Ok(())
}

pub(crate) fn backup(_folder: &str) -> Result<u64, String> {
    Err(crate::lang::tr!("singleplayer.unsupported").to_owned())
}

static HELD: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn is_held(folder: &str) -> bool {
    HELD.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .contains(folder)
}

pub(crate) struct SessionLock {
    folder: String,
}

impl SessionLock {
    pub fn take(folder: &str) -> Result<SessionLock, String> {
        check_folder(folder)?;
        if named::get(&document(folder)).is_none() {
            return Err("The world folder no longer exists.".to_string());
        }
        if !HELD
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(folder.to_owned())
        {
            return Err("This world is already open.".to_string());
        }
        Ok(SessionLock {
            folder: folder.to_owned(),
        })
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        HELD.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.folder);
    }
}
