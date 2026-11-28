use std::fs::File;
use std::io::Write;
use std::os::fd::FromRawFd;

const FALLBACK_DIR: &str = "exports";

pub(crate) fn save_with(
    name: &str,
    mime: &str,
    write: impl FnOnce(&mut dyn Write) -> Result<(), String>,
) -> Result<String, String> {
    let Some(fd) = open_download(name, mime) else {
        return save_fallback(name, write);
    };
    let mut file = unsafe { File::from_raw_fd(fd) };
    let written = write(&mut file).and_then(|()| file.sync_all().map_err(|e| e.to_string()));
    drop(file);
    let kept = close_download(written.is_ok());
    written?;
    let shown = kept
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| name.to_string());
    Ok(format!("Download/Torch Client/{shown}"))
}

fn save_fallback(
    name: &str,
    write: impl FnOnce(&mut dyn Write) -> Result<(), String>,
) -> Result<String, String> {
    let dir = crate::platform::storage::dir().join(FALLBACK_DIR);
    std::fs::create_dir_all(&dir)
        .map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    let path = dir.join(name);
    let mut file =
        File::create(&path).map_err(|e| format!("Could not create {}: {e}", path.display()))?;
    write(&mut file).inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })?;
    Ok(path.display().to_string())
}

fn open_download(name: &str, mime: &str) -> Option<i32> {
    use jni::{JValue, jni_sig, jni_str, objects::JObject};

    let result = crate::platform::java::with_activity(|env, activity| {
        let class =
            crate::platform::java::app_class(env, activity, "com.torchclient.game.Gallery")?;
        let name: JObject = env.new_string(name)?.into();
        let mime: JObject = env.new_string(mime)?.into();
        env.call_static_method(
            &class,
            jni_str!("openDownload"),
            jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)I"),
            &[
                JValue::Object(activity),
                JValue::Object(&name),
                JValue::Object(&mime),
            ],
        )?
        .i()
    });
    match result {
        Some(Ok(fd)) if fd >= 0 => Some(fd),
        Some(Err(e)) => {
            crate::log_warn!("download", "could not open a download: {e}");
            None
        }
        _ => None,
    }
}

fn close_download(keep: bool) -> Option<String> {
    use jni::{JValue, jni_sig, jni_str, objects::JString};

    let result = crate::platform::java::with_activity(|env, activity| {
        let class =
            crate::platform::java::app_class(env, activity, "com.torchclient.game.Gallery")?;
        let answer = env
            .call_static_method(
                &class,
                jni_str!("closeDownload"),
                jni_sig!("(Landroid/app/Activity;Z)Ljava/lang/String;"),
                &[JValue::Object(activity), JValue::Bool(keep)],
            )?
            .l()?;
        if answer.is_null() {
            return Ok(None);
        }
        env.cast_local::<JString>(answer)?
            .try_to_string(env)
            .map(Some)
    });
    match result {
        Some(Ok(name)) => name,
        Some(Err(e)) => {
            crate::log_warn!("download", "could not finish a download: {e}");
            None
        }
        None => None,
    }
}
