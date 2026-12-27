use std::collections::{HashMap, HashSet};

use serde_json::{Value, json};
use wasm_bindgen::JsValue;
use wasm_bindgen_futures::JsFuture;

use super::js;
use super::store::Sounds;

pub(crate) const BITRATE: u32 = 32_000;

const SET_KEY: &str = "set";

async fn wait(promise: js_sys::Promise) -> Result<JsValue, String> {
    JsFuture::from(promise).await.map_err(|e| format!("{e:?}"))
}

async fn current() -> Result<Option<Value>, String> {
    let record = wait(js::mc_sounds_set()).await?;
    let set = record
        .as_string()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok());
    Ok(set.filter(|set| set["version"] == crate::ASSET_VERSION))
}

pub(crate) async fn load() -> Option<Sounds> {
    let set = match current().await {
        Ok(set) => set?,
        Err(e) => {
            crate::log_debug!("audio", "no stored sound set: {e}");
            return None;
        }
    };
    let files = set["files"]
        .as_object()?
        .iter()
        .filter_map(|(key, hash)| Some((key.clone(), hash.as_str()?.to_owned())))
        .collect();
    Some(Sounds::stored(set["defs"].as_str()?.to_owned(), files))
}

pub(crate) async fn begin() -> Result<HashSet<String>, String> {
    js::mc_sounds_persist();
    if current().await?.is_none() {
        wait(js::mc_sounds_remove(js_sys::Array::of1(
            &JsValue::from_str(SET_KEY),
        )))
        .await?;
    }
    keys().await
}

async fn keys() -> Result<HashSet<String>, String> {
    let keys = js_sys::Array::from(&wait(js::mc_sounds_keys()).await?);
    Ok(keys
        .iter()
        .filter_map(|key| key.as_string())
        .filter(|key| key != SET_KEY)
        .collect())
}

pub(crate) async fn put(hash: &str, bytes: &[u8]) -> Result<u64, String> {
    let size = wait(js::mc_sounds_put(hash, bytes, BITRATE)).await?;
    Ok(size.as_f64().unwrap_or(0.0) as u64)
}

pub(crate) async fn finish(defs: String, files: HashMap<String, String>) -> Result<Sounds, String> {
    let set = json!({ "version": crate::ASSET_VERSION, "defs": defs, "files": files }).to_string();
    wait(js::mc_sounds_save_set(&set)).await?;
    let named: HashSet<&str> = files.values().map(String::as_str).collect();
    let stale: js_sys::Array = keys()
        .await?
        .iter()
        .filter(|key| !named.contains(key.as_str()))
        .map(|key| JsValue::from_str(key))
        .collect();
    wait(js::mc_sounds_remove(stale)).await?;
    Ok(Sounds::stored(defs, files))
}

pub(crate) async fn discard() {
    if let Err(e) = wait(js::mc_sounds_clear()).await {
        crate::log_warn!("audio", "could not clear the stored sounds: {e}");
    }
}
