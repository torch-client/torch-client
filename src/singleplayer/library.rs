use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const ABI_VERSION: u32 = 3;
const NAME: &str = "torch_world";

pub(crate) const TW_STARTING: u32 = 0;
pub(crate) const TW_GENERATING: u32 = 1;
pub(crate) const TW_READY: u32 = 2;
pub(crate) const TW_STOPPING: u32 = 3;
pub(crate) const TW_STOPPED: u32 = 4;
pub(crate) const TW_FAILED: u32 = 5;

#[repr(C)]
pub(crate) struct TwWorld {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct TwStatus {
    pub state: u32,
    pub chunks_done: u32,
    pub chunks_total: u32,
}

type AbiVersionFn = unsafe extern "C" fn() -> u32;
type StartFn = unsafe extern "C" fn(*const u8, usize) -> *mut TwWorld;
type PollFn = unsafe extern "C" fn(*mut TwWorld, *mut TwStatus) -> i32;
type WriteFn = unsafe extern "C" fn(*mut TwWorld, *const u8, usize) -> isize;
type ReadFn = unsafe extern "C" fn(*mut TwWorld, *mut u8, usize, u32) -> isize;
type SetPausedFn = unsafe extern "C" fn(*mut TwWorld, bool);
type SaveFn = unsafe extern "C" fn(*mut TwWorld);
type StopFn = unsafe extern "C" fn(*mut TwWorld);
type ErrorFn = unsafe extern "C" fn(*mut TwWorld, *mut u8, usize) -> usize;
type FreeFn = unsafe extern "C" fn(*mut TwWorld);

struct Api {
    start: StartFn,
    poll: PollFn,
    write: WriteFn,
    read: ReadFn,
    set_paused: SetPausedFn,
    save: SaveFn,
    stop: StopFn,
    error: ErrorFn,
    free: FreeFn,
    _library: libloading::Library,
}

static API: OnceLock<Option<Api>> = OnceLock::new();

fn file_name() -> String {
    format!(
        "{}{NAME}{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    )
}

fn beside_executable() -> PathBuf {
    let file = file_name();
    if cfg!(target_os = "android") {
        return file.into();
    }
    match std::env::current_exe() {
        Ok(exe) => exe
            .parent()
            .map_or_else(|| file.clone().into(), |dir| dir.join(&file)),
        Err(_) => file.into(),
    }
}

fn open(path: &Path) -> Result<Api, String> {
    let library = unsafe { libloading::Library::new(path) }
        .map_err(|e| format!("could not load {}: {e}", path.display()))?;
    unsafe {
        let version: AbiVersionFn = *library
            .get::<AbiVersionFn>(b"tw_abi_version\0")
            .map_err(|e| format!("{} has no tw_abi_version: {e}", path.display()))?;
        let found = version();
        if found != ABI_VERSION {
            return Err(format!(
                "{} speaks interface version {found}; this client needs {ABI_VERSION}",
                path.display()
            ));
        }
        macro_rules! symbol {
            ($name:literal, $ty:ty) => {
                *library
                    .get::<$ty>(concat!($name, "\0").as_bytes())
                    .map_err(|e| format!("{} has no {}: {e}", path.display(), $name))?
            };
        }
        Ok(Api {
            start: symbol!("tw_start", StartFn),
            poll: symbol!("tw_poll", PollFn),
            write: symbol!("tw_write", WriteFn),
            read: symbol!("tw_read", ReadFn),
            set_paused: symbol!("tw_set_paused", SetPausedFn),
            save: symbol!("tw_save", SaveFn),
            stop: symbol!("tw_stop", StopFn),
            error: symbol!("tw_error", ErrorFn),
            free: symbol!("tw_free", FreeFn),
            _library: library,
        })
    }
}

fn load() -> Option<Api> {
    let path = beside_executable();
    match open(&path) {
        Ok(api) => {
            crate::log_info!("worlds", "loaded the world library from {}", path.display());
            Some(api)
        }
        Err(e) => {
            crate::log_warn!("worlds", "{e}");
            None
        }
    }
}

fn api() -> Result<&'static Api, String> {
    API.get_or_init(load)
        .as_ref()
        .ok_or_else(|| crate::lang::tr!("singleplayer.library_missing").to_owned())
}

pub(crate) fn ready() -> bool {
    API.get_or_init(load).is_some()
}

pub(crate) struct World {
    api: &'static Api,
    ptr: std::ptr::NonNull<TwWorld>,
}

unsafe impl Send for World {}
unsafe impl Sync for World {}

impl World {
    pub(crate) fn start(config: &str) -> Result<World, String> {
        let api = api()?;
        let ptr = unsafe { (api.start)(config.as_ptr(), config.len()) };
        let ptr = std::ptr::NonNull::new(ptr).ok_or_else(|| {
            crate::log_error!(
                "worlds",
                "tw_start refused the configuration ({} bytes)",
                config.len()
            );
            crate::lang::tr!("singleplayer.bad_config").to_owned()
        })?;
        Ok(World { api, ptr })
    }

    pub(crate) fn poll(&self) -> Option<TwStatus> {
        let mut status = TwStatus::default();
        let code = unsafe { (self.api.poll)(self.ptr.as_ptr(), &mut status) };
        (code == 0).then_some(status)
    }

    pub(crate) fn write(&self, buf: &[u8]) -> bool {
        unsafe { (self.api.write)(self.ptr.as_ptr(), buf.as_ptr(), buf.len()) >= 0 }
    }

    pub(crate) fn read(&self, buf: &mut [u8], timeout_ms: u32) -> Option<usize> {
        let n =
            unsafe { (self.api.read)(self.ptr.as_ptr(), buf.as_mut_ptr(), buf.len(), timeout_ms) };
        usize::try_from(n).ok()
    }

    pub(crate) fn set_paused(&self, paused: bool) {
        unsafe { (self.api.set_paused)(self.ptr.as_ptr(), paused) }
    }

    pub(crate) fn save(&self) {
        unsafe { (self.api.save)(self.ptr.as_ptr()) }
    }

    pub(crate) fn stop(&self) {
        unsafe { (self.api.stop)(self.ptr.as_ptr()) }
    }

    pub(crate) fn error(&self) -> String {
        let mut buf = vec![0u8; 512];
        let len = unsafe { (self.api.error)(self.ptr.as_ptr(), buf.as_mut_ptr(), buf.len()) };
        if len > buf.len() {
            buf.resize(len, 0);
            unsafe { (self.api.error)(self.ptr.as_ptr(), buf.as_mut_ptr(), buf.len()) };
        }
        buf.truncate(len);
        String::from_utf8_lossy(&buf).into_owned()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let done = self
            .poll()
            .is_some_and(|s| matches!(s.state, TW_STOPPED | TW_FAILED));
        if !done {
            crate::log_warn!(
                "worlds",
                "the world had not stopped when it was let go; it is not freed"
            );
            return;
        }
        unsafe { (self.api.free)(self.ptr.as_ptr()) }
    }
}
