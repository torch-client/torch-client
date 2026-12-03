use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

pub(super) fn global() -> JsValue {
    js_sys::global().into()
}

pub(super) fn get(target: &JsValue, name: &str) -> Result<JsValue, JsValue> {
    js_sys::Reflect::get(target, &JsValue::from_str(name))
}

pub(super) async fn call(
    target: &JsValue,
    name: &str,
    args: &[&JsValue],
) -> Result<JsValue, JsValue> {
    let method: js_sys::Function = get(target, name)?.dyn_into()?;
    let list = js_sys::Array::new();
    for arg in args {
        list.push(arg);
    }
    let value = method.apply(target, &list)?;
    JsFuture::from(js_sys::Promise::resolve(&value)).await
}

pub(super) fn is_not_found(error: &JsValue) -> bool {
    get(error, "name")
        .ok()
        .and_then(|name| name.as_string())
        .as_deref()
        == Some("NotFoundError")
}

pub(super) fn cross_origin_isolated() -> bool {
    get(&global(), "crossOriginIsolated")
        .ok()
        .and_then(|v| v.as_bool())
        == Some(true)
}
