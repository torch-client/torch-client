use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicI64, AtomicPtr, AtomicU32, AtomicU64, Ordering,
};
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::RenderSystems;

const REFRESH_HZ: u32 = 60;

const NONE: u64 = u64::MAX;

#[cfg(target_pointer_width = "64")]
const RTLD_NOW: c_int = 2;
#[cfg(target_pointer_width = "32")]
const RTLD_NOW: c_int = 0;

unsafe extern "C" {
    #[link_name = "dlopen"]
    fn libc_dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
    #[link_name = "dlsym"]
    fn libc_dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    #[link_name = "gettid"]
    fn libc_gettid() -> i32;
}

type GetManagerFn = unsafe extern "C" fn() -> *mut c_void;
type CreateSessionFn = unsafe extern "C" fn(*mut c_void, *const i32, usize, i64) -> *mut c_void;
type UpdateTargetFn = unsafe extern "C" fn(*mut c_void, i64) -> c_int;
type ReportActualFn = unsafe extern "C" fn(*mut c_void, i64) -> c_int;

struct Api {
    manager: *mut c_void,
    create_session: CreateSessionFn,
    update_target: UpdateTargetFn,
    report_actual: ReportActualFn,
}

unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Option<Api>> = OnceLock::new();
static DISABLED: AtomicBool = AtomicBool::new(false);

static MAIN_SESSION: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static RENDER_SESSION: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
static MAIN_TARGET_SENT: AtomicI64 = AtomicI64::new(0);
static RENDER_TARGET_SENT: AtomicI64 = AtomicI64::new(0);

static TARGET_NS: AtomicI64 = AtomicI64::new(0);

static SESSIONS_EXPECTED: AtomicU32 = AtomicU32::new(0);
static SESSIONS_CREATED: AtomicU32 = AtomicU32::new(0);
static MAIN_TID: AtomicI32 = AtomicI32::new(0);
static RENDER_TID: AtomicI32 = AtomicI32::new(0);
static CALL_ERROR_LOGGED: AtomicBool = AtomicBool::new(false);

static MAIN_START: AtomicU64 = AtomicU64::new(NONE);
static EXTRACT_NS: AtomicU64 = AtomicU64::new(NONE);
static EXTRACT_TIMED: AtomicBool = AtomicBool::new(false);

static RENDER_START: AtomicU64 = AtomicU64::new(NONE);
static ACQUIRE_START: AtomicU64 = AtomicU64::new(NONE);
static ACQUIRE_END: AtomicU64 = AtomicU64::new(NONE);

fn now_ns() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let nanos = EPOCH.get_or_init(Instant::now).elapsed().as_nanos();
    u64::try_from(nanos).unwrap_or(NONE - 1)
}

fn fail(step: &str) {
    if !DISABLED.swap(true, Ordering::Relaxed) {
        crate::log_info!("perf", "performance hints off: {step}");
    }
}

const TARGET_SHARE_PERCENT: i64 = 78;

fn target_share_percent() -> i64 {
    static CHOSEN: OnceLock<i64> = OnceLock::new();
    *CHOSEN.get_or_init(|| {
        std::env::var("MC_PERF_HINT_SHARE")
            .ok()
            .and_then(|text| text.trim().parse::<i64>().ok())
            .filter(|percent| (10..=100).contains(percent))
            .unwrap_or(TARGET_SHARE_PERCENT)
    })
}

fn period_ns(cap: u32) -> i64 {
    let fps = if cap >= crate::gui::MAX_FPS_UNLIMITED {
        REFRESH_HZ
    } else {
        cap.min(REFRESH_HZ)
    };
    1_000_000_000 / i64::from(fps.max(1)) * target_share_percent() / 100
}

fn target_ns() -> i64 {
    match TARGET_NS.load(Ordering::Relaxed) {
        0 => period_ns(crate::gui::MAX_FPS_UNLIMITED),
        target => target,
    }
}

fn load() -> Result<Api, &'static str> {
    let lib = unsafe { libc_dlopen(c"libandroid.so".as_ptr(), RTLD_NOW) };
    if lib.is_null() {
        return Err("dlopen libandroid.so failed");
    }
    let sym = |name: &CStr| {
        let address = unsafe { libc_dlsym(lib, name.as_ptr()) };
        (!address.is_null()).then_some(address)
    };
    let get_manager = sym(c"APerformanceHint_getManager")
        .ok_or("APerformanceHint_getManager missing (needs Android 13)")?;
    let create_session =
        sym(c"APerformanceHint_createSession").ok_or("APerformanceHint_createSession missing")?;
    let update_target = sym(c"APerformanceHint_updateTargetWorkDuration")
        .ok_or("APerformanceHint_updateTargetWorkDuration missing")?;
    let report_actual = sym(c"APerformanceHint_reportActualWorkDuration")
        .ok_or("APerformanceHint_reportActualWorkDuration missing")?;
    let (get_manager, create_session, update_target, report_actual) = unsafe {
        (
            std::mem::transmute::<*mut c_void, GetManagerFn>(get_manager),
            std::mem::transmute::<*mut c_void, CreateSessionFn>(create_session),
            std::mem::transmute::<*mut c_void, UpdateTargetFn>(update_target),
            std::mem::transmute::<*mut c_void, ReportActualFn>(report_actual),
        )
    };
    let manager = unsafe { get_manager() };
    if manager.is_null() {
        return Err("APerformanceHint_getManager returned null");
    }
    Ok(Api {
        manager,
        create_session,
        update_target,
        report_actual,
    })
}

fn api() -> Option<&'static Api> {
    if DISABLED.load(Ordering::Relaxed) {
        return None;
    }
    API.get_or_init(|| load().map_err(fail).ok()).as_ref()
}

#[derive(Clone, Copy)]
enum Stage {
    Main,
    Render,
}

impl Stage {
    fn slot(self) -> &'static AtomicPtr<c_void> {
        match self {
            Stage::Main => &MAIN_SESSION,
            Stage::Render => &RENDER_SESSION,
        }
    }

    fn target_sent(self) -> &'static AtomicI64 {
        match self {
            Stage::Main => &MAIN_TARGET_SENT,
            Stage::Render => &RENDER_TARGET_SENT,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Stage::Main => "main",
            Stage::Render => "render",
        }
    }
}

fn session(stage: Stage) -> Option<(&'static Api, *mut c_void)> {
    let api = api()?;
    let existing = stage.slot().load(Ordering::Relaxed);
    if !existing.is_null() {
        return Some((api, existing));
    }
    let tid = unsafe { libc_gettid() };
    let target = target_ns();
    let session = unsafe { (api.create_session)(api.manager, &tid, 1, target) };
    if session.is_null() {
        fail(if matches!(stage, Stage::Main) {
            "createSession returned null for the main thread"
        } else {
            "createSession returned null for the render thread"
        });
        return None;
    }
    stage.slot().store(session, Ordering::Relaxed);
    stage.target_sent().store(target, Ordering::Relaxed);
    match stage {
        Stage::Main => MAIN_TID.store(tid, Ordering::Relaxed),
        Stage::Render => RENDER_TID.store(tid, Ordering::Relaxed),
    }
    let created = SESSIONS_CREATED.fetch_add(1, Ordering::Relaxed) + 1;
    if created == SESSIONS_EXPECTED.load(Ordering::Relaxed) {
        crate::log_info!(
            "perf",
            "performance hint sessions created: main tid {}, render tid {}, target {} ns",
            MAIN_TID.load(Ordering::Relaxed),
            RENDER_TID.load(Ordering::Relaxed),
            target,
        );
    }
    Some((api, session))
}

fn existing(stage: Stage) -> Option<(&'static Api, *mut c_void)> {
    let session = stage.slot().load(Ordering::Relaxed);
    if session.is_null() {
        return None;
    }
    Some((api()?, session))
}

fn report(stage: Stage, api: &Api, session: *mut c_void, work_ns: u64) {
    let target = target_ns();
    if stage.target_sent().swap(target, Ordering::Relaxed) != target {
        let code = unsafe { (api.update_target)(session, target) };
        call_error(stage, "updateTargetWorkDuration", code);
    }
    let nanos = i64::try_from(work_ns).unwrap_or(i64::MAX).max(1);
    let code = unsafe { (api.report_actual)(session, nanos) };
    call_error(stage, "reportActualWorkDuration", code);
}

fn call_error(stage: Stage, call: &str, code: c_int) {
    if code != 0 && !CALL_ERROR_LOGGED.swap(true, Ordering::Relaxed) {
        crate::log_info!(
            "perf",
            "{call} on the {} session returned {code}",
            stage.name()
        );
    }
}

fn main_frame_start(
    gui: Option<Res<crate::gui::GuiState>>,
    view: Option<Res<crate::renderer::FrameView>>,
    tracker: Option<Res<crate::renderer::framerate::FramerateLimitTracker>>,
) {
    let start = now_ns();
    if DISABLED.load(Ordering::Relaxed) {
        return;
    }
    let cap = match (gui, view, tracker) {
        (Some(gui), Some(view), Some(tracker)) => tracker.limit(&gui, view.in_world),
        _ => crate::gui::MAX_FPS_UNLIMITED,
    };
    TARGET_NS.store(period_ns(cap), Ordering::Relaxed);
    if session(Stage::Main).is_some() {
        MAIN_START.store(start, Ordering::Relaxed);
    }
}

fn main_frame_end() {
    let end = now_ns();
    let start = MAIN_START.swap(NONE, Ordering::Relaxed);
    let extract = EXTRACT_NS.swap(NONE, Ordering::Relaxed);
    let extract = match (EXTRACT_TIMED.load(Ordering::Relaxed), extract) {
        (false, _) => 0,
        (true, NONE) => return,
        (true, nanos) => nanos,
    };
    if start == NONE || end < start {
        return;
    }
    if let Some((api, session)) = existing(Stage::Main) {
        report(
            Stage::Main,
            api,
            session,
            (end - start).saturating_add(extract),
        );
    }
}

fn render_frame_start() {
    let start = now_ns();
    if session(Stage::Render).is_some() {
        RENDER_START.store(start, Ordering::Relaxed);
    }
}

fn render_acquire_start() {
    ACQUIRE_START.store(now_ns(), Ordering::Relaxed);
}

fn render_acquire_end() {
    ACQUIRE_END.store(now_ns(), Ordering::Relaxed);
}

fn render_frame_end() {
    let end = now_ns();
    let start = RENDER_START.swap(NONE, Ordering::Relaxed);
    let acquire_start = ACQUIRE_START.swap(NONE, Ordering::Relaxed);
    let acquire_end = ACQUIRE_END.swap(NONE, Ordering::Relaxed);
    if start == NONE || acquire_start == NONE || acquire_end == NONE {
        return;
    }
    if !(start <= acquire_start && acquire_start <= acquire_end && acquire_end <= end) {
        return;
    }
    if let Some((api, session)) = existing(Stage::Render) {
        report(
            Stage::Render,
            api,
            session,
            (end - start) - (acquire_end - acquire_start),
        );
    }
}

pub(crate) fn register(app: &mut App) {
    if matches!(std::env::var("MC_EXEC").as_deref(), Ok("mt")) {
        crate::log_info!(
            "perf",
            "performance hints off: MC_EXEC=mt runs systems on pool threads, not one thread per schedule"
        );
        return;
    }
    if crate::platform::env::flag("MC_NO_PERF_HINT") {
        crate::log_info!("perf", "performance hints off: MC_NO_PERF_HINT");
        return;
    }
    app.add_systems(First, main_frame_start.after(bevy::time::TimeSystems))
        .add_systems(Last, main_frame_end);
    let Some(render_app) = app.get_sub_app_mut(bevy::render::RenderApp) else {
        SESSIONS_EXPECTED.store(1, Ordering::Relaxed);
        return;
    };
    SESSIONS_EXPECTED.store(2, Ordering::Relaxed);
    render_app.add_systems(
        bevy::render::Render,
        (
            render_frame_start.before(RenderSystems::ExtractCommands),
            render_acquire_start
                .in_set(RenderSystems::PrepareViews)
                .before(bevy::render::view::prepare_windows),
            render_acquire_end
                .in_set(RenderSystems::PrepareViews)
                .after(bevy::render::view::prepare_windows)
                .before(bevy::render::view::prepare_view_attachments)
                .before(bevy::render::view::prepare_view_targets),
            render_frame_end.in_set(RenderSystems::PostCleanup),
        ),
    );
    if let Some(mut extract) = render_app.take_extract() {
        render_app.set_extract(move |main_world: &mut World, render_world: &mut World| {
            let start = Instant::now();
            extract(main_world, render_world);
            let nanos = u64::try_from(start.elapsed().as_nanos()).unwrap_or(NONE - 1);
            EXTRACT_NS.store(nanos, Ordering::Relaxed);
        });
        EXTRACT_TIMED.store(true, Ordering::Relaxed);
    }
}
