use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use wasm_bindgen::{JsCast, JsValue, prelude::Closure};

use super::backend::LanStatus;
use super::js;
use crate::client::mesh_worker::{error_text, page_url, to_buffer};
use crate::platform::describe_js;

pub(crate) const TW_STARTING: u32 = 0;
pub(crate) const TW_GENERATING: u32 = 1;
pub(crate) const TW_READY: u32 = 2;
pub(crate) const TW_STOPPING: u32 = 3;
pub(crate) const TW_STOPPED: u32 = 4;
pub(crate) const TW_FAILED: u32 = 5;

#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct TwStatus {
    pub state: u32,
    pub chunks_done: u32,
    pub chunks_total: u32,
}

pub(super) const CACHE: &str = "torch-world";

pub(super) fn expected_sha256() -> String {
    page_url("torchWorldSha256", "")
}

pub(super) fn module_url() -> Result<String, String> {
    let relative = page_url("torchWorldWasm", "./torch_world.wasm.gz");
    let base = web_sys::window()
        .and_then(|w| w.location().href().ok())
        .ok_or("the page has no address")?;
    web_sys::Url::new_with_base(&relative, &base)
        .map(|url| url.href())
        .map_err(|e| describe_js(&e))
}

pub(super) async fn open_cache() -> Result<JsValue, String> {
    let caches = js::get(&js::global(), "caches").map_err(|e| describe_js(&e))?;
    if caches.is_undefined() || caches.is_null() {
        return Err("this browser has no Cache Storage".to_owned());
    }
    js::call(&caches, "open", &[&JsValue::from_str(CACHE)])
        .await
        .map_err(|e| describe_js(&e))
}

async fn cached(url: &str) -> Result<bool, String> {
    let cache = open_cache().await?;
    let found = js::call(&cache, "match", &[&JsValue::from_str(url)])
        .await
        .map_err(|e| describe_js(&e))?;
    Ok(!found.is_undefined() && !found.is_null())
}

pub(super) async fn usable() -> bool {
    if !js::cross_origin_isolated() || expected_sha256().is_empty() {
        return false;
    }
    let url = match module_url() {
        Ok(url) => url,
        Err(e) => {
            crate::log_warn!("worlds", "no address for the world module: {e}");
            return false;
        }
    };
    cached(&url).await.unwrap_or_else(|e| {
        crate::log_warn!("worlds", "could not read the world module cache: {e}");
        false
    })
}

const UNKNOWN: u8 = 0;
const ASKING: u8 = 1;
const MISSING: u8 = 2;
const INSTALLED: u8 = 3;

static READY: AtomicU8 = AtomicU8::new(UNKNOWN);

pub(crate) fn ready() -> bool {
    if READY
        .compare_exchange(UNKNOWN, ASKING, Ordering::Relaxed, Ordering::Relaxed)
        .is_ok()
    {
        wasm_bindgen_futures::spawn_local(async {
            let found = if usable().await { INSTALLED } else { MISSING };
            let _ = READY.compare_exchange(ASKING, found, Ordering::Relaxed, Ordering::Relaxed);
        });
    }
    READY.load(Ordering::Relaxed) == INSTALLED
}

pub(super) fn mark_installed() {
    READY.store(INSTALLED, Ordering::Relaxed);
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static RUNNING: RefCell<Option<Handle>> = const { RefCell::new(None) };
}

#[derive(Default)]
struct Seen {
    status: TwStatus,
    error: String,
    to_client: Option<UnboundedSender<Vec<u8>>>,
}

impl Seen {
    fn ended(&self) -> bool {
        matches!(self.status.state, TW_STOPPED | TW_FAILED)
    }

    fn fail(&mut self, error: String) {
        self.status.state = TW_FAILED;
        self.error = error;
        self.to_client = None;
    }
}

pub(super) struct Link {
    pub(super) worker: web_sys::Worker,
    _message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _error: Closure<dyn FnMut(web_sys::Event)>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onerror(None);
        self.worker.terminate();
    }
}

struct Handle {
    id: u64,
    link: Link,
    seen: Rc<RefCell<Seen>>,
    incoming: Option<UnboundedReceiver<Vec<u8>>>,
}

pub(super) fn start_worker(
    mode: &str,
    config: &str,
    data: Vec<u8>,
    mut on_message: impl FnMut(&JsValue) + 'static,
    mut on_error: impl FnMut(String) + 'static,
) -> Result<Link, String> {
    let url = module_url().map_err(|e| {
        crate::log_error!("worlds", "no address for the world module: {e}");
        crate::lang::tr!("singleplayer.web.no_module").to_owned()
    })?;
    let script = page_url("torchWorldWorker", "./world_worker.js");
    let worker = web_sys::Worker::new(&script).map_err(|e| {
        let detail = describe_js(&e);
        crate::log_error!("worlds", "could not start {script}: {detail}");
        crate::lang::trf!("singleplayer.web.no_worker", detail)
    })?;

    let message =
        Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            on_message(&e.data());
        });
    let error = Closure::<dyn FnMut(web_sys::Event)>::new(move |e: web_sys::Event| {
        let text = error_text(&e);
        crate::log_error!("worlds", "the world worker failed: {text}");
        on_error(text);
    });
    worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
    worker.set_onerror(Some(error.as_ref().unchecked_ref()));
    let link = Link {
        worker,
        _message: message,
        _error: error,
    };

    let buffer = to_buffer(&data);
    drop(data);
    let posted = post(
        &link.worker,
        &[
            ("t", JsValue::from_str("start")),
            ("mode", JsValue::from_str(mode)),
            ("cache", JsValue::from_str(CACHE)),
            ("url", JsValue::from_str(&url)),
            ("config", JsValue::from_str(config)),
            ("data", JsValue::from(buffer.clone())),
        ],
        Some(&buffer),
    );
    if !posted {
        crate::log_error!("worlds", "the world worker refused its start message");
        return Err(crate::lang::trf!(
            "singleplayer.web.no_worker",
            "postMessage"
        ));
    }
    Ok(link)
}

pub(super) fn post(
    worker: &web_sys::Worker,
    fields: &[(&str, JsValue)],
    transfer: Option<&js_sys::ArrayBuffer>,
) -> bool {
    let message = js_sys::Object::new();
    for (name, value) in fields {
        if js_sys::Reflect::set(&message, &JsValue::from_str(name), value).is_err() {
            return false;
        }
    }
    match transfer {
        Some(buffer) => worker
            .post_message_with_transfer(&message, &js_sys::Array::of1(buffer))
            .is_ok(),
        None => worker.post_message(&message).is_ok(),
    }
}

fn on_message(seen: &mut Seen, data: &JsValue) {
    let field = |name: &str| js::get(data, name).ok();
    let number = |name: &str| field(name).and_then(|v| v.as_f64()).map_or(0, |n| n as u32);
    let text = |name: &str| field(name).and_then(|v| v.as_string()).unwrap_or_default();
    match field("t").and_then(|t| t.as_string()).as_deref() {
        Some("status") if !seen.ended() => {
            seen.status = TwStatus {
                state: number("state"),
                chunks_done: number("done"),
                chunks_total: number("total"),
            };
            if seen.ended() {
                seen.error = text("error");
                seen.to_client = None;
            }
        }
        Some("status") => {}
        Some("data") => {
            let Some(buffer) = field("data").and_then(|v| v.dyn_into::<js_sys::ArrayBuffer>().ok())
            else {
                return;
            };
            if let Some(to_client) = &seen.to_client {
                let _ = to_client.send(js_sys::Uint8Array::new(&buffer).to_vec());
            }
        }
        Some("fatal") => {
            let error = text("error");
            crate::log_error!("worlds", "the world worker gave up: {error}");
            seen.fail(error);
        }
        _ => crate::log_warn!(
            "worlds",
            "the world worker sent a message this build does not know"
        ),
    }
}

pub(crate) struct World {
    id: u64,
}

impl World {
    pub(crate) fn start(config: &str, data: Vec<u8>) -> Result<World, String> {
        let (to_client, incoming) = unbounded_channel();
        let seen = Rc::new(RefCell::new(Seen {
            to_client: Some(to_client),
            ..Seen::default()
        }));
        let (messages, errors) = (Rc::clone(&seen), Rc::clone(&seen));
        let link = start_worker(
            "world",
            config,
            data,
            move |data| on_message(&mut messages.borrow_mut(), data),
            move |error| errors.borrow_mut().fail(error),
        )?;
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let handle = Handle {
            id,
            link,
            seen,
            incoming: Some(incoming),
        };
        RUNNING.with(|slot| *slot.borrow_mut() = Some(handle));
        Ok(World { id })
    }

    fn with<R>(&self, f: impl FnOnce(&mut Handle) -> R) -> Option<R> {
        RUNNING.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .filter(|h| h.id == self.id)
                .map(f)
        })
    }

    fn send(&self, fields: &[(&str, JsValue)], transfer: Option<&js_sys::ArrayBuffer>) -> bool {
        self.with(|h| !h.seen.borrow().ended() && post(&h.link.worker, fields, transfer))
            .unwrap_or(false)
    }

    pub(crate) fn poll(&self) -> Option<TwStatus> {
        self.with(|h| h.seen.borrow().status)
    }

    pub(crate) fn write(&self, buf: &[u8]) -> bool {
        let buffer = to_buffer(buf);
        self.send(
            &[
                ("t", JsValue::from_str("write")),
                ("data", JsValue::from(buffer.clone())),
            ],
            Some(&buffer),
        )
    }

    pub(crate) fn take_incoming(&self) -> Option<UnboundedReceiver<Vec<u8>>> {
        self.with(|h| h.incoming.take()).flatten()
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        self.send(
            &[
                ("t", JsValue::from_str("pause")),
                ("on", JsValue::from_bool(paused)),
            ],
            None,
        );
    }

    pub(crate) fn save(&self) {
        self.send(&[("t", JsValue::from_str("save"))], None);
    }

    pub(crate) fn stop(&self) {
        self.send(&[("t", JsValue::from_str("stop"))], None);
    }

    pub(crate) fn error(&self) -> String {
        self.with(|h| h.seen.borrow().error.clone())
            .unwrap_or_default()
    }

    pub(crate) fn lan_open(&self, _port: u16) -> Result<u16, i32> {
        Err(-1)
    }

    pub(crate) fn lan_close(&self) {}

    pub(crate) fn lan_set(&self, _guest_commands: bool, _force_game_mode: bool) {}

    pub(crate) fn lan_status(&self) -> LanStatus {
        LanStatus::CLOSED
    }
}

impl Drop for World {
    fn drop(&mut self) {
        RUNNING.with(|slot| {
            let mut slot = slot.borrow_mut();
            let ended = match slot.as_ref().filter(|h| h.id == self.id) {
                Some(handle) => handle.seen.borrow().ended(),
                None => return,
            };
            if !ended {
                crate::log_warn!(
                    "worlds",
                    "the world had not stopped when it was let go; its worker is left running"
                );
                return;
            }
            let handle = slot.take();
            drop(slot);
            drop(handle);
        });
    }
}
