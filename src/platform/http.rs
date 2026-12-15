pub(crate) const USER_AGENT: &str = concat!("torch-client/", env!("CARGO_PKG_VERSION"));

pub(crate) enum Fetched {
    Body(Vec<u8>),
    Cancelled,
}

pub(crate) struct HttpError {
    pub network: bool,
    detail: String,
}

impl HttpError {
    fn network(detail: impl Into<String>) -> HttpError {
        HttpError {
            network: true,
            detail: detail.into(),
        }
    }

    fn other(detail: impl Into<String>) -> HttpError {
        HttpError {
            network: false,
            detail: detail.into(),
        }
    }
}

impl std::fmt::Display for HttpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use super::{Fetched, HttpError, USER_AGENT};
    use std::io::Read;
    use std::sync::OnceLock;

    const CHUNK: usize = 64 * 1024;

    fn chain(e: &dyn std::error::Error) -> String {
        let mut out = e.to_string();
        let mut source = e.source();
        while let Some(cause) = source {
            let next = cause.to_string();
            if !out.ends_with(&next) {
                out.push_str(": ");
                out.push_str(&next);
            }
            source = cause.source();
        }
        out
    }

    fn classify(e: reqwest::Error) -> HttpError {
        let detail = chain(&e);
        if e.is_status() || e.is_builder() || e.is_redirect() {
            HttpError::other(detail)
        } else {
            HttpError::network(detail)
        }
    }

    fn client() -> &'static reqwest::blocking::Client {
        static CLIENT: OnceLock<reqwest::blocking::Client> = OnceLock::new();
        CLIENT.get_or_init(|| {
            crate::install_crypto_provider();
            let builder = reqwest::blocking::Client::builder().user_agent(USER_AGENT);
            #[cfg(target_os = "android")]
            let builder = match crate::android_tls_config() {
                Some(tls) => builder.tls_backend_preconfigured(tls),
                None => builder,
            };
            builder
                .build()
                .unwrap_or_else(|_| reqwest::blocking::Client::new())
        })
    }

    pub(super) async fn get_string(url: &str) -> Result<String, HttpError> {
        client()
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.text())
            .map_err(classify)
    }

    pub(super) async fn get_bytes(
        url: &str,
        expected: u64,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Fetched, HttpError> {
        let mut resp = client()
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .map_err(classify)?;
        let total = if expected > 0 {
            expected
        } else {
            resp.content_length().unwrap_or(0)
        };

        let mut out = Vec::with_capacity(total as usize);
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = resp
                .read(&mut buf)
                .map_err(|e| HttpError::network(chain(&e)))?;
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
            if !progress(out.len() as u64, total) {
                return Ok(Fetched::Cancelled);
            }
        }
        Ok(Fetched::Body(out))
    }

    #[cfg(resource_packs)]
    pub(super) async fn content_length(url: &str) -> Result<Option<u64>, HttpError> {
        client()
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .map(|r| r.content_length())
            .map_err(classify)
    }

    #[cfg(feature = "audio")]
    pub(super) fn get_bytes_blocking(url: &str) -> Result<Vec<u8>, HttpError> {
        client()
            .get(url)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.bytes())
            .map(|b| b.to_vec())
            .map_err(classify)
    }

    #[cfg(explore_modrinth)]
    pub(super) fn get_as_blocking(url: &str, user_agent: &str) -> Result<Vec<u8>, String> {
        client()
            .get(url)
            .header(reqwest::header::USER_AGENT, user_agent)
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.bytes())
            .map(|b| b.to_vec())
            .map_err(|e| e.to_string())
    }

    #[cfg(any(lua_mods, feature = "skins"))]
    pub(super) fn get_status_blocking(url: &str) -> Result<(u16, Vec<u8>), String> {
        let resp = client().get(url).send().map_err(|e| chain(&e))?;
        let status = resp.status().as_u16();
        let body = resp.bytes().map_err(|e| chain(&e))?;
        Ok((status, body.to_vec()))
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use super::{Fetched, HttpError};
    use wasm_bindgen::{JsCast, JsValue};
    use wasm_bindgen_futures::JsFuture;

    fn err(what: &str, e: JsValue) -> String {
        format!("{what}: {e:?}")
    }

    async fn response(url: &str) -> Result<web_sys::Response, HttpError> {
        let window = web_sys::window().ok_or(HttpError::other("no window"))?;
        settled(window.fetch_with_str(url)).await
    }

    async fn settled(fetch: js_sys::Promise) -> Result<web_sys::Response, HttpError> {
        let value = JsFuture::from(fetch)
            .await
            .map_err(|e| HttpError::network(err("fetch failed", e)))?;
        let resp: web_sys::Response = value
            .dyn_into()
            .map_err(|e| HttpError::other(err("not a response", e)))?;
        if !resp.ok() {
            return Err(HttpError::other(format!("http {}", resp.status())));
        }
        Ok(resp)
    }

    pub(super) async fn get_string(url: &str) -> Result<String, HttpError> {
        body_text(response(url).await?).await
    }

    pub(super) async fn get_string_accepting(url: &str, accept: &str) -> Result<String, HttpError> {
        use web_sys::{Headers, Request, RequestInit};

        let window = web_sys::window().ok_or(HttpError::other("no window"))?;
        let headers = Headers::new().map_err(|e| HttpError::other(err("no headers", e)))?;
        headers
            .set("accept", accept)
            .map_err(|e| HttpError::other(err("bad header", e)))?;
        let init = RequestInit::new();
        init.set_headers(&headers);
        let request = Request::new_with_str_and_init(url, &init)
            .map_err(|e| HttpError::other(err("bad request", e)))?;
        body_text(settled(window.fetch_with_request(&request)).await?).await
    }

    async fn body_text(resp: web_sys::Response) -> Result<String, HttpError> {
        let text = JsFuture::from(
            resp.text()
                .map_err(|e| HttpError::other(err("no body", e)))?,
        )
        .await
        .map_err(|e| HttpError::network(err("body failed", e)))?;
        text.as_string()
            .ok_or_else(|| HttpError::other("body is not text"))
    }

    pub(super) async fn get_bytes(
        url: &str,
        expected: u64,
        progress: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Fetched, HttpError> {
        let resp = response(url).await?;
        let total = if expected > 0 {
            expected
        } else {
            resp.headers()
                .get("content-length")
                .ok()
                .flatten()
                .and_then(|v| v.parse().ok())
                .unwrap_or(0)
        };

        let body = resp
            .body()
            .ok_or(HttpError::other("response has no body"))?;
        let reader: web_sys::ReadableStreamDefaultReader = body
            .get_reader()
            .dyn_into()
            .map_err(|e| HttpError::other(err("not a byte reader", e.into())))?;

        let mut out: Vec<u8> = Vec::with_capacity(total as usize);
        loop {
            let chunk = JsFuture::from(reader.read())
                .await
                .map_err(|e| HttpError::network(err("read failed", e)))?;
            let done = js_sys::Reflect::get(&chunk, &JsValue::from_str("done"))
                .map(|v| v.as_bool().unwrap_or(false))
                .unwrap_or(false);
            if done {
                break;
            }
            let value = js_sys::Reflect::get(&chunk, &JsValue::from_str("value"))
                .map_err(|e| HttpError::other(err("chunk has no value", e)))?;
            let array = js_sys::Uint8Array::new(&value);
            let at = out.len();
            out.resize(at + array.length() as usize, 0);
            array.copy_to(&mut out[at..]);
            if !progress(out.len() as u64, total) {
                let _ = reader.cancel();
                return Ok(Fetched::Cancelled);
            }
        }
        Ok(Fetched::Body(out))
    }

    #[cfg(resource_packs)]
    pub(super) async fn content_length(url: &str) -> Result<Option<u64>, HttpError> {
        let resp = response(url).await?;
        if let Some(body) = resp.body() {
            let _ = body.cancel();
        }
        Ok(resp
            .headers()
            .get("content-length")
            .ok()
            .flatten()
            .and_then(|v| v.parse().ok()))
    }

    #[cfg(lua_mods)]
    pub(super) async fn get_status(url: &str) -> Result<(u16, Vec<u8>), String> {
        let window = web_sys::window().ok_or("no window")?;
        let value = JsFuture::from(window.fetch_with_str(url))
            .await
            .map_err(|e| err("fetch failed", e))?;
        let resp: web_sys::Response = value.dyn_into().map_err(|e| err("not a response", e))?;
        let status = resp.status();
        let buffer = JsFuture::from(resp.array_buffer().map_err(|e| err("no body", e))?)
            .await
            .map_err(|e| err("body failed", e))?;
        Ok((status, js_sys::Uint8Array::new(&buffer).to_vec()))
    }
}

pub(crate) async fn get_string(url: &str) -> Result<String, HttpError> {
    imp::get_string(url).await
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn get_string_accepting(url: &str, accept: &str) -> Result<String, HttpError> {
    imp::get_string_accepting(url, accept).await
}

pub(crate) async fn get_bytes(
    url: &str,
    expected: u64,
    progress: &mut dyn FnMut(u64, u64) -> bool,
) -> Result<Fetched, HttpError> {
    imp::get_bytes(url, expected, progress).await
}

#[cfg(resource_packs)]
pub(crate) async fn content_length(url: &str) -> Result<Option<u64>, HttpError> {
    imp::content_length(url).await
}

#[cfg(all(not(target_arch = "wasm32"), feature = "audio"))]
pub(crate) fn get_bytes_blocking(url: &str) -> Result<Vec<u8>, HttpError> {
    imp::get_bytes_blocking(url)
}

#[cfg(all(explore_modrinth, not(target_arch = "wasm32")))]
pub(crate) fn get_as_blocking(url: &str, user_agent: &str) -> Result<Vec<u8>, String> {
    imp::get_as_blocking(url, user_agent)
}

#[cfg(all(any(lua_mods, feature = "skins"), not(target_arch = "wasm32")))]
pub(crate) fn get_status_blocking(url: &str) -> Result<(u16, Vec<u8>), String> {
    imp::get_status_blocking(url)
}

#[cfg(all(lua_mods, target_arch = "wasm32"))]
pub(crate) async fn get_status(url: &str) -> Result<(u16, Vec<u8>), String> {
    imp::get_status(url).await
}
