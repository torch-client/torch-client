use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use parking_lot::Mutex;

#[derive(Clone, Copy)]
pub(crate) enum Taker {
    #[cfg_attr(not(resource_packs), allow(dead_code))]
    Packs = 1,
    #[cfg_attr(not(singleplayer), allow(dead_code))]
    World = 2,
}

static ACCEPTING: AtomicU8 = AtomicU8::new(0);
static OUT: AtomicBool = AtomicBool::new(false);
static FOR: AtomicU8 = AtomicU8::new(0);
static ARRIVED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

const ZIP_TYPES: &str = "application/zip,application/x-zip-compressed,application/octet-stream";

fn staging() -> PathBuf {
    crate::platform::storage::android_private_dir().join(crate::platform::storage::ANDROID_PICKED)
}

pub(crate) fn accept(taker: Taker, on: bool) {
    if on {
        ACCEPTING.fetch_or(taker as u8, Ordering::Relaxed);
    } else {
        ACCEPTING.fetch_and(!(taker as u8), Ordering::Relaxed);
    }
}

pub(crate) fn take(taker: Taker) -> Vec<PathBuf> {
    if FOR.load(Ordering::Relaxed) != taker as u8 {
        return Vec::new();
    }
    if OUT.load(Ordering::Relaxed) {
        poll();
    }
    let arrived = std::mem::take(&mut *ARRIVED.lock());
    if ACCEPTING.load(Ordering::Relaxed) & taker as u8 != 0 {
        return arrived;
    }
    if !arrived.is_empty() {
        crate::log_info!(
            "upload",
            "{} picked file(s) arrived after their screen closed; dropped",
            arrived.len()
        );
    }
    discard(&arrived);
    Vec::new()
}

fn poll() {
    use jni::{jni_sig, jni_str, objects::JString};

    let result = crate::platform::java::with_activity(|env, activity| {
        let class =
            crate::platform::java::app_class(env, activity, "com.torchclient.game.FilePicker")?;
        let answer = env
            .call_static_method(
                &class,
                jni_str!("take"),
                jni_sig!("()Ljava/lang/String;"),
                &[],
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
        Some(Ok(Some(answer))) => {
            OUT.store(false, Ordering::Relaxed);
            let paths: Vec<PathBuf> = answer
                .lines()
                .filter(|l| !l.is_empty())
                .map(PathBuf::from)
                .collect();
            crate::log_info!("upload", "the picker answered with {} file(s)", paths.len());
            ARRIVED.lock().extend(paths);
        }
        Some(Ok(None)) => {}
        Some(Err(e)) => {
            OUT.store(false, Ordering::Relaxed);
            crate::log_warn!(
                "upload",
                "could not ask the file picker for its answer: {e}"
            );
        }
        None => {}
    }
}

pub(crate) fn discard(paths: &[PathBuf]) {
    let root = staging();
    for path in paths {
        if let Some(staged) = path.parent().filter(|dir| dir.starts_with(&root)) {
            let _ = std::fs::remove_dir_all(staged);
        }
    }
}

pub(crate) fn choose(taker: Taker) {
    if OUT.load(Ordering::Relaxed) {
        return;
    }
    let dir = staging();
    discard(&std::mem::take(&mut *ARRIVED.lock()));
    let _ = std::fs::remove_dir_all(&dir);
    FOR.store(taker as u8, Ordering::Relaxed);
    if open(&dir, ZIP_TYPES) {
        OUT.store(true, Ordering::Relaxed);
    }
}

fn open(dir: &Path, types: &str) -> bool {
    use jni::{JValue, jni_sig, jni_str, objects::JObject};

    let result = crate::platform::java::with_activity(|env, activity| {
        let class =
            crate::platform::java::app_class(env, activity, "com.torchclient.game.FilePicker")?;
        let dir: JObject = env.new_string(dir.to_string_lossy())?.into();
        let types: JObject = env.new_string(types)?.into();
        env.call_static_method(
            &class,
            jni_str!("open"),
            jni_sig!("(Landroid/app/Activity;Ljava/lang/String;Ljava/lang/String;)Z"),
            &[
                JValue::Object(activity),
                JValue::Object(&dir),
                JValue::Object(&types),
            ],
        )?
        .z()
    });
    match result {
        Some(Ok(true)) => true,
        Some(Ok(false)) => {
            crate::log_warn!("upload", "the file picker would not open");
            false
        }
        Some(Err(e)) => {
            crate::log_warn!("upload", "could not open the file picker: {e}");
            false
        }
        None => false,
    }
}
