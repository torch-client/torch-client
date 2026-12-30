use std::ffi::{c_char, c_int, c_void};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use jni::{Env, errors::Result, jni_sig, jni_str, objects::JObject};

const GYROSCOPE: c_int = 4;
const ALLOW_NON_CALLBACKS: c_int = 1;
const QUEUE_IDENT: c_int = 1;
const PERIOD_US: i32 = 5_000;
const MAX_GAP_SECS: f32 = 0.1;
const POLL_MS: c_int = 200;
const IDLE: Duration = Duration::from_secs(1);
const STALE: Duration = Duration::from_millis(250);
const ROTATION_EVERY: Duration = Duration::from_millis(500);

#[repr(C)]
#[derive(Clone, Copy)]
struct SensorEvent {
    version: i32,
    sensor: i32,
    kind: i32,
    reserved0: i32,
    timestamp: i64,
    data: [f32; 16],
    flags: u32,
    reserved1: [i32; 3],
}

#[link(name = "android")]
unsafe extern "C" {
    fn ALooper_prepare(opts: c_int) -> *mut c_void;
    fn ALooper_pollOnce(
        timeout_ms: c_int,
        fd: *mut c_int,
        events: *mut c_int,
        data: *mut *mut c_void,
    ) -> c_int;
    fn ASensorManager_getInstanceForPackage(package: *const c_char) -> *mut c_void;
    fn ASensorManager_getDefaultSensor(manager: *mut c_void, kind: c_int) -> *const c_void;
    fn ASensorManager_createEventQueue(
        manager: *mut c_void,
        looper: *mut c_void,
        ident: c_int,
        callback: *const c_void,
        data: *mut c_void,
    ) -> *mut c_void;
    fn ASensorManager_destroyEventQueue(manager: *mut c_void, queue: *mut c_void) -> c_int;
    fn ASensorEventQueue_registerSensor(
        queue: *mut c_void,
        sensor: *const c_void,
        period_us: i32,
        max_latency_us: i64,
    ) -> c_int;
    fn ASensorEventQueue_disableSensor(queue: *mut c_void, sensor: *const c_void) -> c_int;
    fn ASensorEventQueue_getEvents(
        queue: *mut c_void,
        events: *mut SensorEvent,
        count: usize,
    ) -> isize;
}

struct Turned {
    angle: [f32; 2],
    secs: f32,
    taken: Option<Instant>,
    running: bool,
    failed: bool,
}

static TURNED: Mutex<Turned> = Mutex::new(Turned {
    angle: [0.0; 2],
    secs: 0.0,
    taken: None,
    running: false,
    failed: false,
});

#[derive(Clone, Copy, Debug)]
pub(crate) struct Turn {
    pub right: f32,
    pub up: f32,
    pub secs: f32,
}

#[derive(Default)]
pub(crate) struct Reader {
    rotation: i32,
    rotation_read: Option<Instant>,
}

impl Reader {
    pub(crate) fn take(&mut self) -> Option<Turn> {
        if !available() {
            return None;
        }
        let now = Instant::now();
        if self
            .rotation_read
            .is_none_or(|at| now.duration_since(at) >= ROTATION_EVERY)
        {
            self.rotation_read = Some(now);
            if let Some(Ok(rotation)) = crate::platform::java::with_activity(display_rotation) {
                self.rotation = rotation;
            }
        }

        let mut turned = TURNED.lock().unwrap();
        if turned.failed {
            return None;
        }
        let stale = turned
            .taken
            .replace(now)
            .is_none_or(|at| now.duration_since(at) > STALE);
        let [x, y] = std::mem::take(&mut turned.angle);
        let secs = std::mem::take(&mut turned.secs);
        if !turned.running {
            turned.running = true;
            if let Err(e) = std::thread::Builder::new()
                .name("gyroscope".into())
                .spawn(run)
            {
                turned.running = false;
                turned.failed = true;
                crate::log_warn!("input", "gyroscope thread: {e}");
            }
            return None;
        }
        if stale {
            return None;
        }
        let (right, up) = match self.rotation {
            1 => (-y, x),
            2 => (-x, -y),
            3 => (y, -x),
            _ => (x, y),
        };
        Some(Turn { right, up, secs })
    }
}

fn display_rotation(env: &mut Env<'_>, activity: &JObject<'_>) -> Result<i32> {
    let windows = env
        .call_method(
            activity,
            jni_str!("getWindowManager"),
            jni_sig!("()Landroid/view/WindowManager;"),
            &[],
        )?
        .l()?;
    let display = env
        .call_method(
            &windows,
            jni_str!("getDefaultDisplay"),
            jni_sig!("()Landroid/view/Display;"),
            &[],
        )?
        .l()?;
    env.call_method(&display, jni_str!("getRotation"), jni_sig!("()I"), &[])?
        .i()
}

fn sensor() -> (*mut c_void, *const c_void) {
    unsafe {
        let manager = ASensorManager_getInstanceForPackage(c"com.torchclient.game".as_ptr());
        if manager.is_null() {
            return (manager, std::ptr::null());
        }
        (manager, ASensorManager_getDefaultSensor(manager, GYROSCOPE))
    }
}

pub(crate) fn available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| !sensor().1.is_null())
}

fn run() {
    if let Err(step) = listen() {
        crate::log_warn!("input", "gyroscope: {step} failed");
        let mut turned = TURNED.lock().unwrap();
        turned.failed = true;
        turned.running = false;
    }
}

fn listen() -> std::result::Result<(), &'static str> {
    let (manager, sensor) = sensor();
    if sensor.is_null() {
        return Err("getDefaultSensor");
    }
    unsafe {
        let looper = ALooper_prepare(ALLOW_NON_CALLBACKS);
        if looper.is_null() {
            return Err("ALooper_prepare");
        }
        let queue = ASensorManager_createEventQueue(
            manager,
            looper,
            QUEUE_IDENT,
            std::ptr::null(),
            std::ptr::null_mut(),
        );
        if queue.is_null() {
            return Err("createEventQueue");
        }
        if ASensorEventQueue_registerSensor(queue, sensor, PERIOD_US, 0) < 0 {
            ASensorManager_destroyEventQueue(manager, queue);
            return Err("registerSensor");
        }
        crate::log_info!("input", "gyroscope on");
        read_until_idle(queue);
        ASensorEventQueue_disableSensor(queue, sensor);
        ASensorManager_destroyEventQueue(manager, queue);
    }
    crate::log_info!("input", "gyroscope off");
    Ok(())
}

unsafe fn read_until_idle(queue: *mut c_void) {
    let empty = SensorEvent {
        version: 0,
        sensor: 0,
        kind: 0,
        reserved0: 0,
        timestamp: 0,
        data: [0.0; 16],
        flags: 0,
        reserved1: [0; 3],
    };
    let mut events = [empty; 16];
    let mut last: Option<i64> = None;
    loop {
        let read = unsafe {
            ALooper_pollOnce(
                POLL_MS,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            ASensorEventQueue_getEvents(queue, events.as_mut_ptr(), events.len())
        };
        let mut turned = TURNED.lock().unwrap();
        for event in &events[..read.max(0) as usize] {
            if event.kind != GYROSCOPE {
                continue;
            }
            let since = last
                .replace(event.timestamp)
                .map(|at| (event.timestamp - at) as f32 * 1e-9);
            if let Some(dt) = since.filter(|dt| (0.0..=MAX_GAP_SECS).contains(dt)) {
                turned.angle[0] += event.data[0] * dt;
                turned.angle[1] += event.data[1] * dt;
                turned.secs += dt;
            }
        }
        if turned.taken.is_none_or(|at| at.elapsed() > IDLE) {
            turned.running = false;
            return;
        }
    }
}
