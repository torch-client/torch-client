pub(crate) use bevy::platform::time::Instant;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(target_arch = "wasm32")]
pub(crate) use web_time::{SystemTime, UNIX_EPOCH};

pub(crate) fn epoch() -> Instant {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(Instant::now)
}

pub(crate) fn epoch_ms() -> u64 {
    epoch().elapsed().as_millis() as u64
}

pub(crate) fn unix_time() -> std::time::Duration {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
}

#[cfg(unix)]
pub(crate) fn local_secs(secs: i64) -> i64 {
    use core::ffi::{c_char, c_int, c_long};
    #[repr(C)]
    struct Tm {
        fields: [c_int; 9],
        gmtoff: c_long,
        zone: *const c_char,
    }
    unsafe extern "C" {
        fn localtime_r(time: *const c_long, out: *mut Tm) -> *mut Tm;
    }
    let time = secs as c_long;
    let mut tm = Tm {
        fields: [0; 9],
        gmtoff: 0,
        zone: std::ptr::null(),
    };
    if unsafe { localtime_r(&time, &mut tm) }.is_null() {
        return secs;
    }
    secs + i64::from(tm.gmtoff)
}

#[cfg(windows)]
pub(crate) fn local_secs(secs: i64) -> i64 {
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn FileTimeToLocalFileTime(utc: *const FileTime, local: *mut FileTime) -> i32;
    }
    const TO_1601: i64 = 11_644_473_600;
    const STEPS: i64 = 10_000_000;
    let steps = (secs + TO_1601) * STEPS;
    let utc = FileTime {
        low: steps as u32,
        high: (steps >> 32) as u32,
    };
    let mut local = FileTime { low: 0, high: 0 };
    if unsafe { FileTimeToLocalFileTime(&utc, &mut local) } == 0 {
        return secs;
    }
    ((i64::from(local.high) << 32) | i64::from(local.low)) / STEPS - TO_1601
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn local_secs(secs: i64) -> i64 {
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(secs as f64 * 1000.0));
    secs - (date.get_timezone_offset() * 60.0) as i64
}

pub(crate) fn unix_ms() -> u64 {
    unix_time().as_millis() as u64
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn sleep(duration: std::time::Duration) {
    tokio::time::sleep(duration).await;
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn sleep(duration: std::time::Duration) {
    use wasm_bindgen::{JsCast, JsValue};

    let ms = duration.as_millis().min(i32::MAX as u128) as f64;
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        let global = js_sys::global();
        let set_timeout = js_sys::Reflect::get(&global, &JsValue::from_str("setTimeout"));
        match set_timeout {
            Ok(f) if f.is_function() => {
                let f: js_sys::Function = f.unchecked_into();
                if f.call2(&global, &resolve, &JsValue::from_f64(ms)).is_ok() {
                    return;
                }
            }
            _ => {}
        }
        let _ = resolve.call0(&JsValue::NULL);
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn yield_to_browser() {
    use wasm_bindgen::{JsCast, JsValue};

    fn post(resolve: &js_sys::Function) -> Result<(), JsValue> {
        let get =
            |target: &JsValue, key: &str| js_sys::Reflect::get(target, &JsValue::from_str(key));
        let ctor: js_sys::Function = get(&js_sys::global(), "MessageChannel")?.dyn_into()?;
        let channel = js_sys::Reflect::construct(&ctor, &js_sys::Array::new())?;
        let (receiver, sender) = (get(&channel, "port1")?, get(&channel, "port2")?);
        js_sys::Reflect::set(&receiver, &JsValue::from_str("onmessage"), resolve)?;
        let post_message: js_sys::Function = get(&sender, "postMessage")?.dyn_into()?;
        post_message.call1(&sender, &JsValue::UNDEFINED)?;
        Ok(())
    }

    let mut posted = true;
    let promise = js_sys::Promise::new(&mut |resolve, _reject| {
        if post(&resolve).is_err() {
            posted = false;
            let _ = resolve.call0(&JsValue::NULL);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(promise).await;
    if !posted {
        sleep(std::time::Duration::ZERO).await;
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn timeout<F: Future>(
    duration: std::time::Duration,
    future: F,
) -> Result<F::Output, ()> {
    use std::{pin::Pin, task::Poll};

    let mut future = Box::pin(future);
    let mut deadline = Box::pin(sleep(duration));
    std::future::poll_fn(move |cx| {
        if let Poll::Ready(value) = Pin::new(&mut future).poll(cx) {
            return Poll::Ready(Ok(value));
        }
        if Pin::new(&mut deadline).poll(cx).is_ready() {
            return Poll::Ready(Err(()));
        }
        Poll::Pending
    })
    .await
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn timeout<F: Future>(
    duration: std::time::Duration,
    future: F,
) -> Result<F::Output, ()> {
    tokio::time::timeout(duration, future).await.map_err(|_| ())
}
