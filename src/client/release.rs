use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

#[cfg(not(target_arch = "wasm32"))]
use serde_json::Value;

#[cfg(not(target_arch = "wasm32"))]
use crate::platform::executor;
#[cfg(not(target_arch = "wasm32"))]
use crate::platform::http::{self, Fetched};
#[cfg(not(target_arch = "wasm32"))]
use crate::util::hash;

#[cfg(all(singleplayer, not(target_arch = "wasm32")))]
pub(crate) fn tag_api(tag: &str) -> String {
    format!("https://api.github.com/repos/torch-client/torch-client/releases/tags/{tag}")
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReleaseAsset {
    pub tag: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn release_asset(doc: &Value, name: &str) -> Result<ReleaseAsset, String> {
    let tag = doc
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or("GitHub named no release")?;
    let asset = doc
        .get("assets")
        .and_then(Value::as_array)
        .and_then(|assets| {
            assets
                .iter()
                .find(|a| a.get("name").and_then(Value::as_str) == Some(name))
        })
        .ok_or_else(|| format!("Release {tag} has no {name}"))?;
    let url = asset
        .get("browser_download_url")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Release {tag} gives no link to {name}"))?;
    let sha256 = asset
        .get("digest")
        .and_then(Value::as_str)
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .ok_or_else(|| format!("Release {tag} lists no SHA-256 for {name}"))?;
    Ok(ReleaseAsset {
        tag: tag.to_owned(),
        url: url.to_owned(),
        size: asset.get("size").and_then(Value::as_u64).unwrap_or(0),
        sha256: sha256.to_owned(),
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn lookup(api: &str, name: &str) -> Result<ReleaseAsset, String> {
    let body = executor::block_on(http::get_string(api))
        .map_err(|e| format!("Could not reach GitHub: {e}"))?;
    let doc: Value =
        serde_json::from_str(&body).map_err(|e| format!("Could not read GitHub's answer: {e}"))?;
    release_asset(&doc, name)
}

pub(crate) struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    cancel: AtomicBool,
}

impl Progress {
    pub(crate) const fn new() -> Progress {
        Progress {
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            cancel: AtomicBool::new(false),
        }
    }

    pub(crate) fn reset(&self) {
        self.done.store(0, Ordering::Relaxed);
        self.total.store(0, Ordering::Relaxed);
        self.cancel.store(false, Ordering::Relaxed);
    }

    pub(crate) fn get(&self) -> (u64, u64) {
        (
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub(crate) fn report(&self, done: u64, total: u64) -> bool {
        self.done.store(done, Ordering::Relaxed);
        self.total.store(total, Ordering::Relaxed);
        !self.cancel.load(Ordering::Relaxed)
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn download(
    asset: &ReleaseAsset,
    name: &str,
    progress: &Progress,
) -> Result<Option<Vec<u8>>, String> {
    let mut report = |done: u64, total: u64| progress.report(done, total);
    let fetched = executor::block_on(http::get_bytes(&asset.url, asset.size, &mut report))
        .map_err(|e| format!("The download failed: {e}"))?;
    let bytes = match fetched {
        Fetched::Body(bytes) => bytes,
        Fetched::Cancelled => return Ok(None),
    };
    if !hash::sha256_hex(&bytes).eq_ignore_ascii_case(&asset.sha256) {
        return Err(format!("{name} does not match the SHA-256 GitHub lists"));
    }
    Ok(Some(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIGEST: &str = "6df728db737047fb0830b7b13915f0a6d4777fe91731fd4fde5d5c2e9047686b";

    fn release(asset: Value) -> Value {
        serde_json::json!({ "tag_name": "v0.1.4", "assets": [asset] })
    }

    #[test]
    fn finds_the_named_asset_and_its_digest() {
        let doc = release(serde_json::json!({
            "name": "a.zip",
            "size": 7,
            "digest": format!("sha256:{DIGEST}"),
            "browser_download_url": "https://example.com/a.zip",
        }));
        assert_eq!(
            release_asset(&doc, "a.zip"),
            Ok(ReleaseAsset {
                tag: "v0.1.4".to_owned(),
                url: "https://example.com/a.zip".to_owned(),
                size: 7,
                sha256: DIGEST.to_owned(),
            })
        );
        assert!(release_asset(&doc, "b.zip").is_err());
    }

    #[test]
    fn refuses_an_asset_with_no_sha256() {
        let doc = release(serde_json::json!({
            "name": "a.zip",
            "browser_download_url": "https://example.com/a.zip",
        }));
        assert!(release_asset(&doc, "a.zip").is_err());
    }
}
