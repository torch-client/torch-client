pub(crate) fn payload_text(payload: &(dyn std::any::Any + Send)) -> &str {
    payload
        .downcast_ref::<&str>()
        .copied()
        .or_else(|| payload.downcast_ref::<String>().map(|s| s.as_str()))
        .unwrap_or("<non-string panic payload>")
}

pub(crate) fn install_panic_hook() {
    std::panic::set_hook(Box::new(move |info| {
        let msg = payload_text(info.payload());
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("<unnamed>").to_string();
        let location = match info.location() {
            Some(l) => format!("{}:{}:{}", l.file(), l.line(), l.column()),
            None => "<unknown location>".to_string(),
        };

        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let gpu = ADAPTER
            .try_lock()
            .ok()
            .and_then(|line| line.clone())
            .unwrap_or_else(|| String::from("not created yet"));
        let report = format!(
            "\n\
             ==================== PANIC ====================\n\
             thread : {name} ({:?})\n\
             at     : {location}\n\
             message: {msg}\n\
             gpu    : {gpu}\n\
             \n{}\n\
             ===============================================\n",
            thread.id(),
            backtrace.trim_end(),
        );
        #[cfg(not(target_os = "android"))]
        crate::diag::export::try_push(&report);
        #[cfg(target_arch = "wasm32")]
        {
            web_sys::console::error_1(&report.as_str().into());
            print_js_stack();
        }

        #[cfg(not(target_arch = "wasm32"))]
        {
            use std::io::Write as _;
            let mut err = std::io::stderr().lock();
            let _ = err.write_all(report.as_bytes());
            let _ = err.flush();
            write_crash_log(&report);
            crate::diag::session_log::try_line(&report);
        }
    }));
}

static ADAPTER: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(crate) fn adapter() -> Option<String> {
    ADAPTER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

static TERRAIN_TIER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub(crate) fn record_terrain_tier(indirect: bool, count: bool, why: &str) {
    let tier = match (indirect, count) {
        (true, true) => "indirect+count",
        (true, false) => "indirect",
        (false, _) => "direct",
    };
    let _ = TERRAIN_TIER.set(format!("{tier} ({why})"));
}

fn adapter_line(info: &bevy::render::render_resource::WgpuAdapterInfo) -> String {
    format!(
        "{} ({:?}, {:?}), driver {} {}, vendor 0x{:04x} device 0x{:04x}, terrain {}",
        info.name,
        info.backend,
        info.device_type,
        info.driver,
        info.driver_info,
        info.vendor,
        info.device,
        TERRAIN_TIER.get().map_or("not chosen yet", String::as_str),
    )
}

pub(crate) fn record_adapter(info: bevy::prelude::Res<bevy::render::renderer::RenderAdapterInfo>) {
    let line = adapter_line(&info);
    crate::log_info!("render", "gpu: {line}");
    #[cfg(not(target_arch = "wasm32"))]
    {
        let dir = crate::platform::storage::logs_dir();
        if std::fs::create_dir_all(&dir).is_ok() {
            let _ = std::fs::write(dir.join("gpu.txt"), format!("{line}\n"));
        }
    }
    *ADAPTER.lock().unwrap_or_else(|e| e.into_inner()) = Some(line);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn record_quit(why: &str) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let gpu = adapter().unwrap_or_else(|| String::from("not created yet"));
        write_crash_log(&format!("the client quit: {why}\ngpu    : {gpu}\n"));
    });
}

#[cfg(not(target_arch = "wasm32"))]
fn write_crash_log(report: &str) {
    use std::io::Write as _;
    let dir = crate::platform::storage::logs_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let stamp = crate::platform::screenshot::timestamp(crate::platform::screenshot::epoch_secs())
        .replace(['_', '.'], "-");
    let path = dir.join(format!("{stamp}-crash-log.txt"));
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = file.write_all(report.as_bytes());
    }
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn install_alloc_error_hook() {
    std::alloc::set_alloc_error_hook(|layout| {
        struct Line {
            buf: [u8; 96],
            len: usize,
        }
        impl std::fmt::Write for Line {
            fn write_str(&mut self, s: &str) -> std::fmt::Result {
                let n = s.len().min(self.buf.len() - self.len);
                self.buf[self.len..self.len + n].copy_from_slice(&s.as_bytes()[..n]);
                self.len += n;
                Ok(())
            }
        }
        let mut line = Line {
            buf: [0; 96],
            len: 0,
        };
        let _ = std::fmt::Write::write_fmt(
            &mut line,
            format_args!("memory allocation of {} bytes failed", layout.size()),
        );
        let text = std::str::from_utf8(&line.buf[..line.len]).unwrap_or("memory allocation failed");
        web_sys::console::error_1(&js_sys::Error::new(text).into());
    });
}

#[cfg(target_arch = "wasm32")]
fn print_js_stack() {
    const NOISE: [&str; 8] = [
        "panic_report",
        "console_error_panic_hook",
        "::panicking",
        "panic_fmt",
        "rust_begin_unwind",
        "__rust_end_short_backtrace",
        "panic_with_hook",
        "panic_already_borrowed",
    ];

    let error = js_sys::Error::new("");
    let Some(stack) = js_sys::Reflect::get(&error, &"stack".into())
        .ok()
        .and_then(|stack| stack.as_string())
    else {
        return;
    };
    let mut printed = 0;
    for frame in stack.lines() {
        if NOISE.iter().any(|noise| frame.contains(noise)) {
            continue;
        }
        let frame = frame.split("@http").next().unwrap_or(frame);
        let frame = match frame.rfind(".wasm.") {
            Some(i) => &frame[i + ".wasm.".len()..],
            None => frame,
        };
        if frame.trim().is_empty() {
            continue;
        }
        web_sys::console::error_1(&format!("  at {frame}").as_str().into());
        printed += 1;
        if printed == 25 {
            return;
        }
    }
}
