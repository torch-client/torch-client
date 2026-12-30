use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

use wasm_bindgen::{JsCast, prelude::Closure};

use super::msg::{FromWorker, ToWorker};
use crate::platform::describe_js as describe;
use crate::{log_error, log_info, log_warn};

static ACTIVE: AtomicBool = AtomicBool::new(false);

pub fn active() -> bool {
    ACTIVE.load(Ordering::Relaxed)
}

static DIED: AtomicBool = AtomicBool::new(false);

fn deactivate() {
    if ACTIVE.swap(false, Ordering::Relaxed) {
        DIED.store(true, Ordering::Relaxed);
    }
}

pub fn take_died() -> bool {
    DIED.swap(false, Ordering::Relaxed)
}

thread_local! {
    static WORKER: RefCell<Option<Handle>> = const { RefCell::new(None) };
}

struct Handle {
    worker: web_sys::Worker,
    _message: Closure<dyn FnMut(web_sys::MessageEvent)>,
    _error: Closure<dyn FnMut(web_sys::Event)>,
}

fn worker_url() -> String {
    page_url("torchWorker", "./worker.js")
}

pub(crate) fn page_url(global: &str, fallback: &str) -> String {
    js_sys::Reflect::get(&js_sys::global(), &global.into())
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| fallback.to_string())
}

pub(crate) fn error_text(e: &web_sys::Event) -> String {
    js_sys::Reflect::get(e, &"message".into())
        .ok()
        .and_then(|v| v.as_string())
        .unwrap_or_else(|| "the script did not load".to_string())
}

pub fn spawn(assets: &[u8]) -> bool {
    if active() {
        return true;
    }
    let options = web_sys::WorkerOptions::new();
    options.set_type(web_sys::WorkerType::Module);
    let worker = match web_sys::Worker::new_with_options(&worker_url(), &options) {
        Ok(worker) => worker,
        Err(e) => {
            log_warn!(
                "mesh",
                "no mesh worker ({}); meshing and lighting stay in the frame",
                describe(&e)
            );
            return false;
        }
    };

    let message =
        Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
            on_message(e)
        });
    let error = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| {
        deactivate();
        let message = error_text(&e);
        log_error!(
            "mesh",
            "the mesh worker failed ({message}); meshing falls back to the frame"
        );
    });
    worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
    worker.set_onerror(Some(error.as_ref().unchecked_ref()));

    let init = js_sys::Object::new();
    let assets = worker_assets(assets).unwrap_or_else(|| to_buffer(assets));
    let ok = js_sys::Reflect::set(&init, &"module".into(), &wasm_bindgen::module()).is_ok()
        && js_sys::Reflect::set(&init, &"assets".into(), &assets).is_ok()
        && worker
            .post_message_with_transfer(&init, &js_sys::Array::of1(&assets))
            .is_ok();
    if !ok {
        log_warn!("mesh", "the mesh worker could not be handed the module");
        return false;
    }

    WORKER.with(|slot| {
        *slot.borrow_mut() = Some(Handle {
            worker,
            _message: message,
            _error: error,
        });
    });
    ACTIVE.store(true, Ordering::Relaxed);
    send(&ToWorker::current_options());
    log_info!("mesh", "meshing and lighting moved to a worker");
    true
}

fn worker_skips(key: &str) -> bool {
    const SKIPPED: [&str; 5] = [
        "assets/minecraft/font/",
        "assets/minecraft/lang/",
        "assets/minecraft/texts/",
        "assets/minecraft/shaders/",
        "data/minecraft/structure/",
    ];
    if key.strip_prefix("assets/minecraft/") == Some(crate::ASSET_PROBE) {
        return false;
    }
    if let Some(texture) = key.strip_prefix("assets/minecraft/textures/") {
        return !texture.starts_with("block/") && !texture.starts_with("colormap/");
    }
    key.starts_with(".sounds")
        || key == ".languages"
        || SKIPPED.iter().any(|prefix| key.starts_with(prefix))
}

fn worker_assets(packed: &[u8]) -> Option<js_sys::ArrayBuffer> {
    use crate::platform::assets::{ARCHIVE_MAGIC, read_table};

    let (table, blobs_at) = read_table(&mut &packed[..]).ok()?;
    let mut head = ARCHIVE_MAGIC.to_vec();
    head.extend_from_slice(&[0; 4]);
    let mut count = 0u32;
    let mut runs: Vec<std::ops::Range<usize>> = Vec::new();
    let mut at = blobs_at as usize;
    for (key, len) in &table {
        let from = at;
        at = at.checked_add(*len as usize)?;
        if worker_skips(key) {
            continue;
        }
        count += 1;
        head.extend_from_slice(&(key.len() as u32).to_le_bytes());
        head.extend_from_slice(key.as_bytes());
        head.extend_from_slice(&len.to_le_bytes());
        match runs.last_mut() {
            Some(run) if run.end == from => run.end = at,
            _ => runs.push(from..at),
        }
    }
    if at > packed.len() {
        return None;
    }
    head[8..12].copy_from_slice(&count.to_le_bytes());

    let total = head.len() + runs.iter().map(|run| run.len()).sum::<usize>();
    let array = js_sys::Uint8Array::new_with_length(total as u32);
    let mut to = 0;
    for part in std::iter::once(&head[..]).chain(runs.iter().map(|run| &packed[run.clone()])) {
        let end = to + part.len() as u32;
        array.subarray(to, end).copy_from(part);
        to = end;
    }
    log_info!(
        "mesh",
        "the worker gets {total} of the archive's {} bytes",
        packed.len()
    );
    Some(array.buffer())
}

pub fn send(msg: &ToWorker) {
    WORKER.with(|slot| {
        let slot = slot.borrow();
        let Some(handle) = slot.as_ref() else { return };
        let posted = super::tally::time(
            msg.name(),
            || {
                let buffer = to_buffer(&msg.encode());
                let ok = handle
                    .worker
                    .post_message_with_transfer(&buffer, &js_sys::Array::of1(&buffer))
                    .is_ok();
                (ok, buffer.byte_length() as u64)
            },
            |&(_, bytes)| bytes,
        );
        if !posted.0 {
            deactivate();
            log_error!("mesh", "the mesh worker stopped accepting messages");
        }
    });
}

pub(crate) fn to_buffer(bytes: &[u8]) -> js_sys::ArrayBuffer {
    let array = js_sys::Uint8Array::new_with_length(bytes.len() as u32);
    array.copy_from(bytes);
    array.buffer()
}

fn on_message(event: web_sys::MessageEvent) {
    let data = event.data();
    if let Some(text) = data.as_string() {
        deactivate();
        log_error!("mesh", "the mesh worker could not start: {text}");
        return;
    }
    let Some(buffer) = data.dyn_ref::<js_sys::ArrayBuffer>() else {
        return;
    };
    let bytes = js_sys::Uint8Array::new(buffer).to_vec();
    let Some(msg) = super::tally::time(
        "decode",
        || FromWorker::decode(&bytes),
        |_| bytes.len() as u64,
    ) else {
        log_warn!(
            "mesh",
            "the mesh worker sent a message this build cannot read"
        );
        return;
    };
    let (name, n) = match &msg {
        FromWorker::Sections { chunks, edits, .. } => ("sections", chunks.len() + edits.len()),
        FromWorker::Light(delta) => ("light", delta.sections.len()),
        FromWorker::Ready | FromWorker::Failed(_) => ("other", 0),
    };
    super::tally::time(name, || apply(msg), |_| n as u64);
    super::tally::flush("page  ");
}

fn apply(msg: FromWorker) {
    match msg {
        FromWorker::Ready => crate::log_debug!("mesh", "the mesh worker is ready"),
        FromWorker::Failed(message) => {
            deactivate();
            log_error!("mesh", "the mesh worker gave up: {message}");
        }
        FromWorker::Sections {
            chunks,
            edits,
            columns,
            lost,
        } => {
            let Some(shared) = crate::SHARED.get() else {
                return;
            };
            let count = chunks.len() + edits.len();
            crate::diag::add(crate::diag::Stat::SectionsMeshed, count as u64);
            super::note_received(count);
            {
                let mut s = shared.lock().unwrap();
                let session = &mut s.session;
                supersede(session, &chunks, &edits);
                session.meshed_columns.appended(chunks.len());
                session.pending_chunks.extend(chunks);
                session.pending_edits.extend(edits);
                for key in columns {
                    session.meshed_columns.mark(key);
                }
            }
            for (cx, cz) in lost {
                crate::client::worldsync::mesh_worker_lost(cx, cz);
            }
        }
        FromWorker::Light(delta) => {
            let map = crate::client::worldsync::light_map();
            let mut map = map.write();
            map.set_lowest_section(delta.lowest);
            for (sec, layers) in delta.sections {
                map.put_section(sec, layers);
            }
            for (col, lit, top) in delta.columns {
                map.set_column(col, lit, top);
            }
            for col in delta.removed {
                map.drop_column(col);
            }
        }
    }
}

fn supersede(
    session: &mut crate::session::SessionState,
    chunks: &[crate::renderer::PendingSection],
    edits: &[crate::renderer::PendingSection],
) {
    if session.pending_chunks.is_empty() && session.pending_edits.is_empty() {
        return;
    }
    let fresh: std::collections::HashSet<(i32, i32, i32)> = chunks
        .iter()
        .chain(edits)
        .map(|p| (p.chunk_x, p.chunk_z, p.sec_y))
        .collect();
    let keep =
        |p: &crate::renderer::PendingSection| !fresh.contains(&(p.chunk_x, p.chunk_z, p.sec_y));
    session
        .meshed_columns
        .retain_chunks(&mut session.pending_chunks, keep);
    session.pending_edits.retain(keep);
}
