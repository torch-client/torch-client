pub(crate) fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    (lower.starts_with("http://") || lower.starts_with("https://"))
        && !url.chars().any(|c| {
            c.is_control()
                || matches!(
                    c,
                    ' ' | '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}'
                )
        })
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
    {
        let url = url.to_owned();
        std::thread::spawn(move || {
            if !native(std::ffi::OsStr::new(&url)) {
                crate::platform::clipboard::set(&url);
            }
        });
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
    let path = path.to_owned();
    std::thread::spawn(move || native(path.as_os_str()));
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn native(target: &std::ffi::OsStr) -> bool {
    #[cfg(windows)]
    {
        shell::open(target)
    }
    #[cfg(not(windows))]
    {
        let program = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        std::process::Command::new(program)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

#[cfg(windows)]
mod shell {
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;

    const COINIT_APARTMENTTHREADED: u32 = 0x2;
    const COINIT_DISABLE_OLE1DDE: u32 = 0x4;
    const SW_SHOWNORMAL: i32 = 1;

    #[link(name = "ole32")]
    unsafe extern "system" {
        fn CoInitializeEx(reserved: *const c_void, flags: u32) -> i32;
        fn CoUninitialize();
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            window: *mut c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut c_void;
    }

    fn wide(text: &OsStr) -> Option<Vec<u16>> {
        let mut out: Vec<u16> = text.encode_wide().collect();
        if out.contains(&0) {
            return None;
        }
        out.push(0);
        Some(out)
    }

    pub(super) fn open(target: &OsStr) -> bool {
        let (Some(operation), Some(target)) = (wide(OsStr::new("open")), wide(target)) else {
            return false;
        };
        let com = unsafe {
            CoInitializeEx(
                ptr::null(),
                COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE,
            )
        };
        let result = unsafe {
            ShellExecuteW(
                ptr::null_mut(),
                operation.as_ptr(),
                target.as_ptr(),
                ptr::null(),
                ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if com >= 0 {
            unsafe { CoUninitialize() };
        }
        result as isize > 32
    }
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
        assert!(is_web_url("https://example.com/?a=1&b=2"));
        for c in ['"', '<', '>', '\\', '^', '`', '{', '|', '}'] {
            assert!(!is_web_url(&format!("https://example.com/a{c}b")), "{c}");
        }
    }
}
