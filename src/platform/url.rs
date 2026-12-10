pub(crate) fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && !url.chars().any(|c| c.is_control() || c == ' ')
}

#[cfg(all(target_arch = "wasm32", feature = "asset_download"))]
pub(crate) fn page_is_local() -> bool {
    web_sys::window()
        .and_then(|w| w.location().protocol().ok())
        .is_some_and(|p| p == "file:" || p == "content:")
}

pub(crate) fn open(url: &str) {
    if !is_web_url(url) {
        return;
    }
    #[cfg(target_arch = "wasm32")]
    {
        let opened = web_sys::window()
            .and_then(|w| w.open_with_url_and_target(url, "_blank").ok())
            .flatten()
            .is_some();
        if !opened {
            crate::platform::clipboard::set(url);
        }
    }
    #[cfg(target_os = "android")]
    if !android(url) {
        crate::platform::clipboard::set(url);
    }
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    match native(url) {
        Ok(mut child) => {
            let url = url.to_owned();
            std::thread::spawn(move || {
                if !child.wait().is_ok_and(|s| s.success()) {
                    crate::platform::clipboard::set(&url);
                }
            });
        }
        Err(_) => crate::platform::clipboard::set(url),
    }
}

#[cfg(target_os = "android")]
fn android(url: &str) -> bool {
    use jni::{JValue, jni_sig, jni_str, objects::JObject};

    let result = crate::platform::java::with_activity(|env, activity| {
        let class = crate::platform::java::app_class(env, activity, "com.torchclient.game.Links")?;
        let url: JObject = env.new_string(url)?.into();
        env.call_static_method(
            &class,
            jni_str!("open"),
            jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)Z"),
            &[JValue::Object(activity), JValue::Object(&url)],
        )?
        .z()
    });
    match result {
        Some(Ok(opened)) => opened,
        Some(Err(e)) => {
            crate::log_warn!("url", "could not open a link: {e}");
            false
        }
        None => false,
    }
}

pub(crate) fn open_folder(path: &std::path::Path) {
    #[cfg(any(target_arch = "wasm32", target_os = "android"))]
    let _ = path;
    #[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
    open_folder_native(path);
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn open_folder_native(path: &std::path::Path) {
    if let Err(e) = std::fs::create_dir_all(path) {
        crate::log_warn!("url", "could not create {}: {e}", path.display());
        return;
    }
    let _ = native(path.as_os_str());
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn native(url: impl AsRef<std::ffi::OsStr>) -> std::io::Result<std::process::Child> {
    let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(target_os = "windows") {
        ("cmd", &["/C", "start", ""])
    } else {
        ("xdg-open", &[])
    };
    std::process::Command::new(program)
        .args(args)
        .arg(url)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_http_urls_are_opened() {
        assert!(is_web_url("https://example.com/a?b=c"));
        assert!(is_web_url("http://example.com"));
        assert!(!is_web_url("file:///etc/passwd"));
        assert!(!is_web_url("javascript:alert(1)"));
        assert!(!is_web_url("https://example.com/a b"));
        assert!(!is_web_url("https://example.com/\na"));
    }
}
