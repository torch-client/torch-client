use std::cell::RefCell;
use std::collections::HashMap;
#[cfg(seed_lod)]
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(seed_lod)]
use wasm_bindgen::JsCast;
use wasm_bindgen::JsValue;

use super::js;
use super::library::{Link, post, start_worker};
use super::locate::{TW_LOCATE_PENDING, TwLocateResult};
#[cfg(seed_lod)]
use super::locate::{TwSurfacePoint, TwSurfaceTile};

#[derive(Default)]
struct Said {
    job: u32,
    located: Option<(i32, TwLocateResult)>,
    #[cfg(seed_lod)]
    tiles: VecDeque<(TwSurfaceTile, Vec<TwSurfacePoint>)>,
    #[cfg(seed_lod)]
    biomes: Vec<String>,
    error: Option<String>,
}

struct Query {
    link: Link,
    said: Rc<RefCell<Said>>,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(1);

thread_local! {
    static OPEN: RefCell<HashMap<u64, Query>> = RefCell::new(HashMap::new());
}

fn on_message(said: &mut Said, data: &JsValue) {
    let field = |name: &str| js::get(data, name).ok();
    let number = |name: &str| field(name).and_then(|v| v.as_f64()).unwrap_or(0.0);
    match field("t").and_then(|t| t.as_string()).as_deref() {
        Some("located") => {
            if number("job") as u32 == said.job {
                let found = TwLocateResult {
                    x: number("x") as i32,
                    y: number("y") as i32,
                    z: number("z") as i32,
                    chunks_checked: number("checked") as u32,
                };
                said.located = Some((number("code") as i32, found));
            }
        }
        #[cfg(seed_lod)]
        Some("biomes") => {
            if let Some(names) = field("names") {
                said.biomes = js_sys::Array::from(&names)
                    .iter()
                    .filter_map(|n| n.as_string())
                    .collect();
            }
        }
        #[cfg(seed_lod)]
        Some("tile") => {
            let Some(buffer) =
                field("points").and_then(|v| v.dyn_into::<js_sys::ArrayBuffer>().ok())
            else {
                return;
            };
            let points = js_sys::Uint8Array::new(&buffer)
                .to_vec()
                .chunks_exact(4)
                .map(|b| TwSurfacePoint {
                    height: i16::from_le_bytes([b[0], b[1]]),
                    biome: u16::from_le_bytes([b[2], b[3]]),
                })
                .collect();
            let tile = TwSurfaceTile {
                x: number("x") as i32,
                z: number("z") as i32,
                step: number("step") as u32,
                size: number("size") as u32,
            };
            said.tiles.push_back((tile, points));
        }
        Some("fatal") => {
            said.error = Some(
                field("error")
                    .and_then(|v| v.as_string())
                    .unwrap_or_default(),
            );
        }
        _ => crate::log_warn!(
            "worlds",
            "a query worker sent a message this build does not know"
        ),
    }
}

fn open(mode: &str, options: &str, data: Vec<u8>) -> Result<u64, String> {
    let said = Rc::new(RefCell::new(Said::default()));
    let (messages, errors) = (Rc::clone(&said), Rc::clone(&said));
    let link = start_worker(
        mode,
        options,
        data,
        move |data| on_message(&mut messages.borrow_mut(), data),
        move |error| errors.borrow_mut().error = Some(error),
    )?;
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    OPEN.with(|open| open.borrow_mut().insert(id, Query { link, said }));
    Ok(id)
}

fn close(id: u64) {
    let query = OPEN.with(|open| open.borrow_mut().remove(&id));
    drop(query);
}

fn send(id: u64, fields: &[(&str, JsValue)]) {
    OPEN.with(|open| {
        if let Some(query) = open.borrow().get(&id) {
            post(&query.link.worker, fields, None);
        }
    });
}

fn with_said<R>(id: u64, f: impl FnOnce(&mut Said) -> R) -> Option<R> {
    OPEN.with(|open| {
        open.borrow()
            .get(&id)
            .map(|query| f(&mut query.said.borrow_mut()))
    })
}

#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
pub(crate) struct Locator(u64);

#[cfg_attr(not(feature = "click_gui"), allow(dead_code))]
impl Locator {
    pub(crate) fn new(options: &str, data: Vec<u8>) -> Result<Locator, String> {
        open("locate", options, data).map(Locator)
    }

    pub(crate) fn start(&self, query: &str, dimension: u32, at: [i32; 3]) -> bool {
        let job = with_said(self.0, |said| {
            said.job += 1;
            said.located = None;
            said.job
        });
        send(
            self.0,
            &[
                ("t", JsValue::from_str("locate")),
                ("job", JsValue::from(job.unwrap_or(0))),
                ("query", JsValue::from_str(query)),
                ("dimension", JsValue::from(dimension)),
                ("x", JsValue::from(at[0])),
                ("y", JsValue::from(at[1])),
                ("z", JsValue::from(at[2])),
            ],
        );
        true
    }

    pub(crate) fn poll(&self) -> (i32, TwLocateResult) {
        with_said(self.0, |said| {
            if said.error.is_some() {
                return (-1, TwLocateResult::default());
            }
            said.located
                .take()
                .unwrap_or((TW_LOCATE_PENDING, TwLocateResult::default()))
        })
        .unwrap_or((-1, TwLocateResult::default()))
    }

    pub(crate) fn cancel(&self) {
        send(self.0, &[("t", JsValue::from_str("cancel"))]);
    }

    pub(crate) fn error(&self) -> String {
        with_said(self.0, |said| said.error.clone())
            .flatten()
            .unwrap_or_default()
    }
}

impl Drop for Locator {
    fn drop(&mut self) {
        close(self.0);
    }
}

#[cfg(seed_lod)]
pub(crate) struct Surface(u64);

#[cfg(seed_lod)]
impl Surface {
    pub(crate) fn new(options: &str, data: Vec<u8>) -> Result<Surface, String> {
        open("surface", options, data).map(Surface)
    }

    pub(crate) fn request(&self, tile: TwSurfaceTile) {
        send(
            self.0,
            &[
                ("t", JsValue::from_str("tile")),
                ("x", JsValue::from(tile.x)),
                ("z", JsValue::from(tile.z)),
                ("step", JsValue::from(tile.step)),
                ("size", JsValue::from(tile.size)),
            ],
        );
    }

    pub(crate) fn poll(
        &self,
        _: usize,
    ) -> Result<Option<(TwSurfaceTile, Vec<TwSurfacePoint>)>, String> {
        with_said(self.0, |said| match &said.error {
            Some(error) => Err(error.clone()),
            None => Ok(said.tiles.pop_front()),
        })
        .unwrap_or_else(|| Err("its worker is gone".to_owned()))
    }

    pub(crate) fn biome(&self, id: u32) -> Option<String> {
        with_said(self.0, |said| said.biomes.get(id as usize).cloned()).flatten()
    }
}

#[cfg(seed_lod)]
impl Drop for Surface {
    fn drop(&mut self) {
        close(self.0);
    }
}
