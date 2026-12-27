macro_rules! counted {
    (
        $(#[$m:meta])*
        $vis:vis enum $name:ident / $count:ident { $($(#[$vm:meta])* $v:ident,)* }
    ) => {
        $(#[$m])*
        #[derive(Clone, Copy)]
        #[repr(usize)]
        $vis enum $name { $($(#[$vm])* $v,)* }

        const $count: usize = [$($name::$v),*].len();
    };
}

pub(crate) mod alloc;
pub(crate) mod budget;
pub(crate) mod export;
mod layer;
pub(crate) mod panic_report;
#[cfg(feature = "profiling")]
pub(crate) mod profiling;
mod runtime;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod session_log;
mod stats;
mod watchdog;

pub use layer::{custom_layers, fmt_layer};
pub use runtime::{CPU_METRICS, MEMORY_METRICS, Runtime, runtime};
pub use stats::{Counts, Stat, add, bump, counts, get};
#[cfg(not(target_arch = "wasm32"))]
pub use watchdog::light_thread_died;
pub use watchdog::{
    Phase, TickGuard, force_disconnect_pending, note_bot_stopped, note_bot_update,
    note_cache_center, note_chunk_packet, note_event, note_frame, note_leaving, note_packet,
    note_packet_detail, note_sent_packet, note_view, on_chunk_received, on_connected,
    on_disconnected, on_spawned, set_watching, start_watchdog, timed, trace_enabled,
    tracing_packets,
};

#[cfg_attr(not(feature = "profiling"), allow(unused_imports))]
pub use runtime::ThreadCpu;
#[cfg_attr(
    not(any(feature = "profiling", feature = "budget")),
    allow(unused_imports)
)]
pub use runtime::thread_cpu;

#[cfg_attr(
    any(not(feature = "benchmark_feature"), target_arch = "wasm32"),
    allow(unused_imports)
)]
pub(crate) use runtime::core_count;

use std::sync::OnceLock;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Debug,
    Info,
    Warn,
    Error,
}

impl Level {
    fn label(self) -> &'static str {
        match self {
            Level::Debug => "debug",
            Level::Info => "info ",
            Level::Warn => "warn ",
            Level::Error => "error",
        }
    }
}

pub fn line(level: Level, tag: &str, msg: &str) {
    let mut out = String::with_capacity(msg.len() + 16);
    for (i, part) in msg.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(level.label());
        out.push(' ');
        out.push_str(&format!("{tag:<7}"));
        out.push(' ');
        out.push_str(part);
    }
    #[cfg(not(target_os = "android"))]
    export::push(&out);
    #[cfg(not(target_arch = "wasm32"))]
    if !(tag == "chat" && level == Level::Info) {
        session_log::line(&out);
    }
    emit(level, &out);
}

#[cfg(target_arch = "wasm32")]
fn emit(level: Level, out: &str) {
    let text = wasm_bindgen::JsValue::from_str(out);
    match level {
        Level::Error => web_sys::console::error_1(&text),
        Level::Warn => web_sys::console::warn_1(&text),
        Level::Debug | Level::Info => web_sys::console::log_1(&text),
    }
}

#[cfg(target_os = "android")]
fn emit(level: Level, out: &str) {
    use crate::platform::logcat;
    let priority = match level {
        Level::Debug => logcat::DEBUG,
        Level::Info => logcat::INFO,
        Level::Warn => logcat::WARN,
        Level::Error => logcat::ERROR,
    };
    logcat::log(priority, out);
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn emit(_level: Level, out: &str) {
    use std::io::Write as _;
    let mut err = std::io::stderr().lock();
    let _ = err.write_all(out.as_bytes());
    let _ = err.write_all(b"\n");
}

pub fn debug_on(tag: &str) -> bool {
    static TAGS: OnceLock<Vec<String>> = OnceLock::new();
    let tags = TAGS.get_or_init(|| {
        let mut tags: Vec<String> = std::env::var("MC_DEBUG")
            .unwrap_or_default()
            .split(',')
            .map(|t| t.trim().to_ascii_lowercase())
            .filter(|t| !t.is_empty())
            .collect();
        for (var, tag) in [
            ("MC_DEBUG_CHUNKS", "chunks"),
            ("MC_DEBUG_LIGHT", "light"),
            ("MC_TRACE", "packet"),
        ] {
            if crate::platform::env::flag(var) {
                tags.push(tag.to_string());
            }
        }
        tags
    });
    tags.iter().any(|t| t == "all" || t == tag)
}

#[macro_export]
macro_rules! log_info {
    ($tag:expr, $($arg:tt)*) => {
        $crate::diag::line($crate::diag::Level::Info, $tag, &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_warn {
    ($tag:expr, $($arg:tt)*) => {
        $crate::diag::line($crate::diag::Level::Warn, $tag, &format!($($arg)*))
    };
}

#[macro_export]
macro_rules! log_error {
    ($tag:expr, $($arg:tt)*) => {
        $crate::diag::line($crate::diag::Level::Error, $tag, &format!($($arg)*))
    };
}

pub fn first_time(tag: &str, msg: &str) -> bool {
    use std::hash::{Hash, Hasher};
    const LIMIT: usize = 4096;
    static SEEN: std::sync::Mutex<Option<std::collections::HashSet<u64>>> =
        std::sync::Mutex::new(None);
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (tag, msg).hash(&mut hasher);
    let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let seen = seen.get_or_insert_with(Default::default);
    seen.len() < LIMIT && seen.insert(hasher.finish())
}

#[macro_export]
macro_rules! log_warn_once {
    ($tag:expr, $($arg:tt)*) => {{
        let msg = format!($($arg)*);
        if $crate::diag::first_time($tag, &msg) {
            $crate::diag::line($crate::diag::Level::Warn, $tag, &msg);
        }
    }};
}

#[macro_export]
macro_rules! log_debug {
    ($tag:expr, $($arg:tt)*) => {
        if $crate::diag::debug_on($tag) {
            $crate::diag::line($crate::diag::Level::Debug, $tag, &format!($($arg)*));
        }
    };
}
