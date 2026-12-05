use jni::{JValue, jni_sig, jni_str, objects::JObject, objects::JString};

const CLASS: &str = "com.torchclient.game.LogExport";

pub(crate) fn open() -> bool {
    let result = crate::platform::java::with_activity(|env, activity| {
        let class = crate::platform::java::app_class(env, activity, CLASS)?;
        env.call_static_method(
            &class,
            jni_str!("openFiles"),
            jni_sig!("(Landroid/app/Activity;)Z"),
            &[JValue::Object(activity)],
        )?
        .z()
    });
    match result {
        Some(Ok(opened)) => opened,
        Some(Err(e)) => {
            crate::log_warn!("files", "could not open the game files: {e}");
            false
        }
        None => false,
    }
}

pub(crate) fn share(path: &std::path::Path, subject: &str) -> bool {
    let Ok(rel) = path.strip_prefix(crate::platform::storage::dir()) else {
        return false;
    };
    let id = rel.to_string_lossy().replace('\\', "/");
    let result = crate::platform::java::with_activity(|env, activity| {
        let class = crate::platform::java::app_class(env, activity, CLASS)?;
        let id: JObject = env.new_string(id.as_str())?.into();
        let subject: JObject = env.new_string(subject)?.into();
        env.call_static_method(
            &class,
            jni_str!("share"),
            jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)Z"),
            &[
                JValue::Object(activity),
                JValue::Object(&id),
                JValue::Object(&subject),
            ],
        )?
        .z()
    });
    match result {
        Some(Ok(shared)) => shared,
        Some(Err(e)) => {
            crate::log_warn!("files", "could not share {id}: {e}");
            false
        }
        None => false,
    }
}

pub(crate) fn device() -> Option<String> {
    let result = crate::platform::java::with_activity(|env, activity| {
        let class = crate::platform::java::app_class(env, activity, CLASS)?;
        let answer = env
            .call_static_method(
                &class,
                jni_str!("device"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
            )?
            .l()?;
        env.cast_local::<JString>(answer)?.try_to_string(env)
    });
    match result {
        Some(Ok(device)) => Some(device),
        _ => None,
    }
}
