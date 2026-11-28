use crate::platform::time::Instant;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

pub const MEMORY_METRICS: bool = cfg!(any(
    target_os = "linux",
    target_os = "android",
    target_arch = "wasm32"
));

pub const CPU_METRICS: bool = cfg!(any(target_os = "linux", target_os = "android"));

#[derive(Clone, Copy, Default)]
pub struct Runtime {
    pub rss_bytes: u64,
    pub rss_anon_bytes: u64,
    pub heap_live_bytes: u64,
    pub heap_live_allocs: usize,
    pub heap_alloc_per_sec: f64,
    pub heap_churn_by_site: [f64; super::alloc::Site::COUNT],
    pub cpu_percent: f32,
    pub cores: usize,
    pub rx_per_sec: f64,
    pub tx_per_sec: f64,
    pub rx_total: u64,
    pub tx_total: u64,
    pub read_lag_ms: u64,
    pub rx_queued: usize,
}

struct RuntimeSampler {
    at: Instant,
    cpu_ticks: u64,
    rx: u64,
    tx: u64,
    allocated: u64,
    churn: [u64; super::alloc::Site::COUNT],
    last: Runtime,
}

static SAMPLER: Mutex<Option<RuntimeSampler>> = Mutex::new(None);

const SAMPLE_WINDOW: Duration = Duration::from_millis(500);

pub fn runtime() -> Runtime {
    let now = Instant::now();
    let rx = azalea_protocol::traffic::rx();
    let tx = azalea_protocol::traffic::tx();
    let mut guard = SAMPLER.lock().unwrap();

    let (heap_live_bytes, heap_live_allocs) = super::alloc::live();
    let allocated = super::alloc::total_allocated();
    let churn = super::alloc::churn_by_site();

    let Some(prev) = guard.as_mut() else {
        let sample = RuntimeSampler {
            at: now,
            cpu_ticks: cpu_ticks(),
            rx,
            tx,
            allocated,
            churn,
            last: Runtime {
                rss_bytes: rss_bytes(),
                rss_anon_bytes: rss_anon_bytes(),
                heap_live_bytes,
                heap_live_allocs,
                cores: core_count(),
                rx_total: rx,
                tx_total: tx,
                read_lag_ms: azalea_protocol::traffic::read_lag().as_millis() as u64,
                rx_queued: azalea_protocol::traffic::rx_queued(),
                ..Runtime::default()
            },
        };
        let out = sample.last;
        *guard = Some(sample);
        return out;
    };

    let elapsed = now.duration_since(prev.at);
    if elapsed < SAMPLE_WINDOW {
        prev.last.rx_total = rx;
        prev.last.tx_total = tx;
        prev.last.read_lag_ms = azalea_protocol::traffic::read_lag().as_millis() as u64;
        prev.last.rx_queued = azalea_protocol::traffic::rx_queued();
        return prev.last;
    }

    let secs = elapsed.as_secs_f64();
    let ticks = cpu_ticks();
    let cpu_secs = ticks.saturating_sub(prev.cpu_ticks) as f64 / 100.0;

    prev.last = Runtime {
        rss_bytes: rss_bytes(),
        rss_anon_bytes: rss_anon_bytes(),
        heap_live_bytes,
        heap_live_allocs,
        heap_alloc_per_sec: allocated.saturating_sub(prev.allocated) as f64 / secs,
        heap_churn_by_site: std::array::from_fn(|i| {
            churn[i].saturating_sub(prev.churn[i]) as f64 / secs
        }),
        cpu_percent: (cpu_secs / secs * 100.0) as f32,
        cores: core_count(),
        rx_per_sec: rx.saturating_sub(prev.rx) as f64 / secs,
        tx_per_sec: tx.saturating_sub(prev.tx) as f64 / secs,
        rx_total: rx,
        tx_total: tx,
        read_lag_ms: azalea_protocol::traffic::read_lag().as_millis() as u64,
        rx_queued: azalea_protocol::traffic::rx_queued(),
    };
    prev.at = now;
    prev.cpu_ticks = ticks;
    prev.rx = rx;
    prev.tx = tx;
    prev.allocated = allocated;
    prev.churn = churn;
    prev.last
}

#[cfg(target_arch = "wasm32")]
fn wasm_linear_memory_bytes() -> u64 {
    #[wasm_bindgen::prelude::wasm_bindgen(inline_js = "
        export function mc_memory_byte_length(memory) {
            return memory.buffer.byteLength;
        }
    ")]
    unsafe extern "C" {
        #[wasm_bindgen(catch)]
        fn mc_memory_byte_length(
            memory: &wasm_bindgen::JsValue,
        ) -> Result<f64, wasm_bindgen::JsValue>;
    }

    mc_memory_byte_length(&wasm_bindgen::memory()).unwrap_or(0.0) as u64
}

fn rss_bytes() -> u64 {
    #[cfg(target_arch = "wasm32")]
    return wasm_linear_memory_bytes();

    #[cfg(not(target_arch = "wasm32"))]
    return proc_kb_field("/proc/self/status", "VmRSS:");
}

#[cfg(not(target_arch = "wasm32"))]
fn proc_kb_field(path: &str, key: &str) -> u64 {
    if !MEMORY_METRICS {
        return 0;
    }
    let Ok(text) = std::fs::read_to_string(path) else {
        return 0;
    };
    text.lines()
        .find_map(|line| line.strip_prefix(key))
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse::<u64>().ok())
        .map_or(0, |kb| kb * 1024)
}

fn rss_anon_bytes() -> u64 {
    #[cfg(target_arch = "wasm32")]
    return wasm_linear_memory_bytes();

    #[cfg(not(target_arch = "wasm32"))]
    return proc_kb_field("/proc/self/status", "RssAnon:");
}

fn cpu_ticks() -> u64 {
    #[cfg(target_arch = "wasm32")]
    return 0;

    #[cfg(not(target_arch = "wasm32"))]
    {
        if !CPU_METRICS {
            return 0;
        }
        let Ok(stat) = std::fs::read_to_string("/proc/self/stat") else {
            return 0;
        };
        let Some(after) = stat.rsplit_once(')').map(|(_, rest)| rest) else {
            return 0;
        };
        let mut fields = after.split_whitespace().skip(11);
        let utime: u64 = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let stime: u64 = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        utime + stime
    }
}

#[cfg_attr(not(any(feature = "profiling", feature = "budget")), allow(dead_code))]
pub struct ThreadCpu {
    pub name: String,
    pub percent: f32,
}

#[cfg_attr(not(any(feature = "profiling", feature = "budget")), allow(dead_code))]
pub fn thread_cpu() -> Vec<ThreadCpu> {
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    return Vec::new();

    #[cfg(any(target_os = "linux", target_os = "android"))]
    return proc_thread_cpu();
}

#[cfg_attr(not(any(feature = "profiling", feature = "budget")), allow(dead_code))]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn proc_thread_cpu() -> Vec<ThreadCpu> {
    use std::collections::HashMap;

    static PREV: Mutex<Option<(Instant, HashMap<u32, (String, u64)>)>> = Mutex::new(None);

    let now = Instant::now();
    let mut sample: HashMap<u32, (String, u64)> = HashMap::new();
    let tasks = match std::fs::read_dir("/proc/self/task") {
        Ok(tasks) => tasks,
        Err(_) => return Vec::new(),
    };
    for entry in tasks.flatten() {
        let Ok(tid) = entry.file_name().to_string_lossy().parse::<u32>() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let (before, after) = match (stat.find('('), stat.rfind(')')) {
            (Some(a), Some(b)) if b > a => (&stat[a + 1..b], &stat[b + 1..]),
            _ => continue,
        };
        let mut fields = after.split_whitespace().skip(11);
        let utime: u64 = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        let stime: u64 = fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        sample.insert(tid, (before.to_owned(), utime + stime));
    }

    let mut guard = PREV.lock().unwrap();
    let out = match guard.as_ref() {
        Some((at, prev)) => {
            let secs = now.duration_since(*at).as_secs_f64();
            let hz = clock_hz() as f64;
            let mut out: Vec<ThreadCpu> = Vec::new();
            if secs > 0.0 {
                for (tid, (name, ticks)) in &sample {
                    let before = prev.get(tid).map(|(_, t)| *t).unwrap_or(0);
                    let delta = ticks.saturating_sub(before) as f64;
                    let percent = (delta / hz / secs * 100.0) as f32;
                    if percent >= 0.5 {
                        out.push(ThreadCpu {
                            name: name.clone(),
                            percent,
                        });
                    }
                }
            }
            out.sort_by(|a, b| b.percent.total_cmp(&a.percent));
            out
        }
        None => Vec::new(),
    };
    *guard = Some((now, sample));
    out
}

#[cfg_attr(not(any(feature = "profiling", feature = "budget")), allow(dead_code))]
#[cfg(any(target_os = "linux", target_os = "android"))]
fn clock_hz() -> u64 {
    static HZ: OnceLock<u64> = OnceLock::new();
    *HZ.get_or_init(|| {
        const SC_CLK_TCK: i32 = if cfg!(target_os = "android") { 6 } else { 2 };
        let hz = unsafe { libc_sysconf(SC_CLK_TCK) };
        if hz > 0 { hz as u64 } else { 100 }
    })
}

#[cfg_attr(not(any(feature = "profiling", feature = "budget")), allow(dead_code))]
#[cfg(any(target_os = "linux", target_os = "android"))]
unsafe extern "C" {
    #[link_name = "sysconf"]
    fn libc_sysconf(name: i32) -> i64;
}

#[cfg_attr(not(feature = "budget"), allow(dead_code))]
#[cfg(all(
    any(target_os = "linux", target_os = "android"),
    target_pointer_width = "64"
))]
pub(crate) fn thread_cpu_us() -> Option<u64> {
    #[repr(C)]
    struct Timespec {
        sec: i64,
        nsec: i64,
    }
    unsafe extern "C" {
        #[link_name = "clock_gettime"]
        fn libc_clock_gettime(clock: i32, time: *mut Timespec) -> i32;
    }
    const CLOCK_THREAD_CPUTIME_ID: i32 = 3;

    let mut time = Timespec { sec: 0, nsec: 0 };
    let failed = unsafe { libc_clock_gettime(CLOCK_THREAD_CPUTIME_ID, &mut time) } != 0;
    if failed || time.sec < 0 || time.nsec < 0 {
        return None;
    }
    Some(time.sec as u64 * 1_000_000 + time.nsec as u64 / 1_000)
}

#[cfg_attr(not(feature = "budget"), allow(dead_code))]
#[cfg(not(all(
    any(target_os = "linux", target_os = "android"),
    target_pointer_width = "64"
)))]
pub(crate) fn thread_cpu_us() -> Option<u64> {
    None
}

#[cfg_attr(not(feature = "budget"), allow(dead_code))]
#[cfg(any(target_os = "linux", target_os = "android"))]
pub(crate) fn current_cpu() -> Option<usize> {
    unsafe extern "C" {
        #[link_name = "sched_getcpu"]
        fn libc_sched_getcpu() -> i32;
    }
    let cpu = unsafe { libc_sched_getcpu() };
    usize::try_from(cpu).ok()
}

#[cfg_attr(not(feature = "budget"), allow(dead_code))]
#[cfg(not(any(target_os = "linux", target_os = "android")))]
pub(crate) fn current_cpu() -> Option<usize> {
    None
}

#[cfg_attr(not(feature = "budget"), allow(dead_code))]
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn major_faults() -> Option<u64> {
    if !CPU_METRICS {
        return None;
    }
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    let (_, after) = stat.rsplit_once(')')?;
    after.split_whitespace().nth(9)?.parse().ok()
}

pub(crate) fn core_count() -> usize {
    static CORES: OnceLock<usize> = OnceLock::new();
    *CORES.get_or_init(|| {
        std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
    })
}

pub(super) fn reset_sampler() {
    *SAMPLER.lock().unwrap() = None;
}
