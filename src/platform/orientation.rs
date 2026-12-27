#[cfg_attr(not(feature = "mobile_ui"), allow(dead_code))]
pub(crate) const SUPPORTED: bool = cfg!(target_os = "android");

#[cfg_attr(not(feature = "mobile_ui"), allow(dead_code))]
pub(crate) fn set_portrait(on: bool) {
    #[cfg(target_os = "android")]
    android::set_portrait(on);
    #[cfg(not(target_os = "android"))]
    let _ = on;
}

#[cfg(target_os = "android")]
mod android {
    use jni::{Env, JValue, errors::Result, jni_sig, jni_str, objects::JObject};

    const SENSOR_LANDSCAPE: i32 = 6;
    const SENSOR_PORTRAIT: i32 = 7;

    pub(super) fn set_portrait(on: bool) {
        let orientation = if on {
            SENSOR_PORTRAIT
        } else {
            SENSOR_LANDSCAPE
        };
        match crate::platform::java::with_activity(|env, activity| {
            request(env, activity, orientation)
        }) {
            None => crate::log_warn!("render", "orientation: no AndroidApp yet"),
            Some(Ok(())) => crate::log_info!(
                "render",
                "orientation: asked for {}",
                if on { "portrait" } else { "landscape" }
            ),
            Some(Err(e)) => crate::log_warn!("render", "orientation: request failed: {e}"),
        }
    }

    fn request(env: &mut Env<'_>, activity: &JObject<'_>, orientation: i32) -> Result<()> {
        env.call_method(
            activity,
            jni_str!("setRequestedOrientation"),
            jni_sig!("(I)V"),
            &[JValue::Int(orientation)],
        )?;
        Ok(())
    }
}
