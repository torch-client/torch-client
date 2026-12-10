use std::io::Read;

use wasm_bindgen::JsValue;

use super::super::js;
use super::super::library::{self, CACHE};
use super::{PROGRESS, Stage, set_stage};
use crate::platform::describe_js;
use crate::platform::http::{self, Fetched};

pub(crate) fn unsupported_local_page() -> bool {
    crate::platform::url::page_is_local() && !js::cross_origin_isolated()
}

pub(crate) fn start() {
    if !super::begin() {
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        set_stage(match install().await {
            Ok(true) => Stage::Done,
            Ok(false) => Stage::Idle,
            Err(e) => {
                crate::log_warn!("worlds", "installing the world module failed: {e}");
                Stage::Failed(e)
            }
        });
    });
}

async fn install() -> Result<bool, String> {
    if !js::cross_origin_isolated() {
        crate::log_warn!(
            "worlds",
            "the page is not cross-origin isolated; the world module cannot run"
        );
        return Err(crate::lang::tr!("singleplayer.web.not_isolated").to_owned());
    }
    let expected = library::expected_sha256();
    if expected.is_empty() {
        crate::log_warn!("worlds", "this build names no world module");
        return Err(crate::lang::tr!("singleplayer.web.no_module").to_owned());
    }
    let url = library::module_url().map_err(|e| {
        crate::log_warn!("worlds", "no address for the world module: {e}");
        crate::lang::tr!("singleplayer.web.no_module").to_owned()
    })?;
    if library::usable().await {
        library::mark_installed();
        return Ok(true);
    }

    set_stage(Stage::Downloading);
    let mut report = |done: u64, total: u64| PROGRESS.report(done, total);
    let fetched = http::get_bytes(&url, 0, &mut report).await.map_err(|e| {
        crate::log_warn!("worlds", "could not download {url}: {e}");
        crate::lang::trf!("singleplayer.web.download_failed", e)
    })?;
    let packed = match fetched {
        Fetched::Body(bytes) => bytes,
        Fetched::Cancelled => return Ok(false),
    };

    set_stage(Stage::Installing);
    let mut module = Vec::new();
    let unpacked = flate2::read::GzDecoder::new(packed.as_slice()).read_to_end(&mut module);
    drop(packed);
    if let Err(e) = unpacked {
        crate::log_warn!("worlds", "{url} is not a gzip stream: {e}");
        return Err(crate::lang::tr!("singleplayer.web.damaged").to_owned());
    }
    let found = crate::util::hash::sha256_hex(&module);
    if !found.eq_ignore_ascii_case(&expected) {
        crate::log_warn!(
            "worlds",
            "{url} unpacks to SHA-256 {found}; the page names {expected}"
        );
        return Err(crate::lang::tr!("singleplayer.web.damaged").to_owned());
    }
    keep(&url, &module).await.map_err(|e| {
        crate::log_warn!("worlds", "could not keep the world module: {e}");
        crate::lang::trf!("singleplayer.web.not_kept", e)
    })?;
    crate::log_info!(
        "worlds",
        "installed the world module from {url}, {} bytes",
        module.len()
    );
    library::mark_installed();
    Ok(true)
}

async fn keep(url: &str, module: &[u8]) -> Result<(), String> {
    let js_error = |e: JsValue| describe_js(&e);
    let cache = library::open_cache().await?;
    let headers = web_sys::Headers::new().map_err(js_error)?;
    headers
        .set("content-type", "application/wasm")
        .map_err(js_error)?;
    let init = web_sys::ResponseInit::new();
    init.set_headers(&headers);
    let body = js_sys::Uint8Array::from(module);
    let response: JsValue =
        web_sys::Response::new_with_opt_buffer_source_and_init(Some(&*body), &init)
            .map_err(js_error)?
            .into();
    js::call(&cache, "put", &[&JsValue::from_str(url), &response])
        .await
        .map_err(js_error)?;

    let keys = js::call(&cache, "keys", &[]).await.map_err(js_error)?;
    for request in js_sys::Array::from(&keys).iter() {
        let key = js::get(&request, "url")
            .ok()
            .and_then(|v| v.as_string())
            .unwrap_or_default();
        if key == url {
            continue;
        }
        match js::call(&cache, "delete", &[&request]).await {
            Ok(_) => crate::log_info!(
                "worlds",
                "deleted the older world module {key} from {CACHE}"
            ),
            Err(e) => crate::log_warn!(
                "worlds",
                "could not delete {key} from {CACHE}: {}",
                describe_js(&e)
            ),
        }
    }
    Ok(())
}
