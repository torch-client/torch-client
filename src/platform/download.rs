use wasm_bindgen::JsCast;

#[cfg(any(feature = "asset_download", feature = "world_download"))]
pub(crate) fn save(name: &str, bytes: &[u8], mime: &str) -> Result<(), String> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(mime);
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &options)
        .map_err(|e| super::describe_js(&e))?;
    save_blob(name, &blob)
}

pub(crate) fn save_blob(name: &str, blob: &web_sys::Blob) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| super::describe_js(&e);
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;
    let url = web_sys::Url::create_object_url_with_blob(blob).map_err(js)?;

    let anchor: web_sys::HtmlAnchorElement = document
        .create_element("a")
        .map_err(js)?
        .dyn_into()
        .map_err(|_| "not an anchor")?;
    anchor.set_href(&url);
    anchor.set_download(name);
    anchor.click();
    let _ = web_sys::Url::revoke_object_url(&url);
    Ok(())
}

#[cfg(feature = "world_download")]
#[derive(Clone)]
pub(crate) struct Picked(wasm_bindgen::JsValue);

#[cfg(feature = "world_download")]
impl Picked {
    pub(crate) fn name(&self) -> Option<String> {
        js_sys::Reflect::get(&self.0, &"name".into())
            .ok()?
            .as_string()
    }
}

#[cfg(feature = "world_download")]
pub(crate) enum Pick {
    Chosen(Picked),
    Unsupported,
    Cancelled,
}

#[cfg(feature = "world_download")]
pub(crate) async fn pick(
    name: &str,
    description: &str,
    mime: &str,
    ext: &str,
) -> Result<Pick, String> {
    use js_sys::{Array, Function, Object, Reflect};
    use wasm_bindgen::JsValue;

    let js = |e: JsValue| super::describe_js(&e);
    let window: JsValue = web_sys::window().ok_or("no window")?.into();
    let Ok(f) = Reflect::get(&window, &"showSaveFilePicker".into()) else {
        return Ok(Pick::Unsupported);
    };
    let Some(f) = f.dyn_ref::<Function>() else {
        return Ok(Pick::Unsupported);
    };
    let accept = Object::new();
    Reflect::set(&accept, &mime.into(), &Array::of1(&ext.into())).map_err(js)?;
    let kind = Object::new();
    Reflect::set(&kind, &"description".into(), &description.into()).map_err(js)?;
    Reflect::set(&kind, &"accept".into(), &accept).map_err(js)?;
    let options = Object::new();
    Reflect::set(&options, &"suggestedName".into(), &name.into()).map_err(js)?;
    Reflect::set(&options, &"types".into(), &Array::of1(&kind)).map_err(js)?;

    let promise = f.call1(&window, &options).map_err(js)?;
    let promise: js_sys::Promise = promise
        .dyn_into()
        .map_err(|_| "the picker returned no promise")?;
    match wasm_bindgen_futures::JsFuture::from(promise).await {
        Ok(handle) => Ok(Pick::Chosen(Picked(handle))),
        Err(e) if error_name(&e).as_deref() == Some("AbortError") => Ok(Pick::Cancelled),
        Err(e) => Err(js(e)),
    }
}

#[cfg(feature = "world_download")]
pub(crate) async fn write_picked(handle: &Picked, bytes: &[u8]) -> Result<(), String> {
    use js_sys::{Object, Reflect};
    use wasm_bindgen::JsValue;
    use wasm_bindgen_futures::JsFuture;

    let js = |e: JsValue| super::describe_js(&e);
    let call =
        |target: &JsValue, method: &str, args: &[JsValue]| -> Result<js_sys::Promise, String> {
            let f: js_sys::Function = Reflect::get(target, &method.into())
                .map_err(js)?
                .dyn_into()
                .map_err(|_| format!("no {method}"))?;
            let out = f
                .apply(target, &args.iter().collect::<js_sys::Array>())
                .map_err(js)?;
            out.dyn_into()
                .map_err(|_| format!("{method} returned no promise"))
        };

    let mode = Object::new();
    Reflect::set(&mode, &"mode".into(), &"readwrite".into()).map_err(js)?;
    if let Ok(p) = call(&handle.0, "queryPermission", &[mode.into()]) {
        let state = JsFuture::from(p).await.map_err(js)?;
        if state.as_string().as_deref() != Some("granted") {
            return Err("the browser no longer lets the page write the chosen file".to_string());
        }
    }
    let stream = JsFuture::from(call(&handle.0, "createWritable", &[])?)
        .await
        .map_err(js)?;
    let data: JsValue = js_sys::Uint8Array::from(bytes).into();
    JsFuture::from(call(&stream, "write", &[data])?)
        .await
        .map_err(js)?;
    JsFuture::from(call(&stream, "close", &[])?)
        .await
        .map_err(js)?;
    Ok(())
}

#[cfg(feature = "world_download")]
fn error_name(e: &wasm_bindgen::JsValue) -> Option<String> {
    js_sys::Reflect::get(e, &"name".into()).ok()?.as_string()
}
