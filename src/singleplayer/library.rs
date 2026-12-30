use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::backend::LanStatus;
use super::locate::TwLocateResult;
#[cfg(seed_lod)]
use super::locate::{TwSurfacePoint, TwSurfaceTile};

const ABI_VERSION: u32 = 6;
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

#[repr(C)]
#[derive(Clone, Copy)]
struct TwLanStatus {
    port: i32,
    guest_commands: u8,
    force_game_mode: u8,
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
type LanOpenFn = unsafe extern "C" fn(*mut TwWorld, u16) -> i32;
type LanCloseFn = unsafe extern "C" fn(*mut TwWorld);
type LanSetFn = unsafe extern "C" fn(*mut TwWorld, bool, bool);
type LanStatusFn = unsafe extern "C" fn(*mut TwWorld, *mut TwLanStatus) -> i32;

#[repr(C)]
pub(crate) struct TwLocator {
    _private: [u8; 0],
}

type LocatorNewFn = unsafe extern "C" fn(*const u8, usize) -> *mut TwLocator;
type LocateStartFn =
    unsafe extern "C" fn(*mut TwLocator, *const u8, usize, u32, i32, i32, i32) -> i32;
type LocatePollFn = unsafe extern "C" fn(*mut TwLocator, *mut TwLocateResult) -> i32;
type LocateCancelFn = unsafe extern "C" fn(*mut TwLocator);
type LocatorErrorFn = unsafe extern "C" fn(*mut TwLocator, *mut u8, usize) -> usize;
type LocatorFreeFn = unsafe extern "C" fn(*mut TwLocator);

#[cfg(seed_lod)]
#[repr(C)]
pub(crate) struct TwSurface {
    _private: [u8; 0],
}

#[cfg(seed_lod)]
type SurfaceNewFn = unsafe extern "C" fn(*const u8, usize) -> *mut TwSurface;
#[cfg(seed_lod)]
type SurfaceRequestFn = unsafe extern "C" fn(*const TwSurface, i32, i32, u32, u32) -> i32;
#[cfg(seed_lod)]
type SurfacePollFn =
    unsafe extern "C" fn(*const TwSurface, *mut TwSurfaceTile, *mut TwSurfacePoint, usize) -> i32;
#[cfg(seed_lod)]
type SurfaceErrorFn = unsafe extern "C" fn(*const TwSurface, *mut u8, usize) -> usize;
#[cfg(seed_lod)]
type SurfaceBiomeFn = unsafe extern "C" fn(*const TwSurface, u32, *mut u8, usize) -> usize;
#[cfg(seed_lod)]
type SurfaceFreeFn = unsafe extern "C" fn(*mut TwSurface);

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
    lan_open: LanOpenFn,
    lan_close: LanCloseFn,
    lan_set: LanSetFn,
    lan_status: LanStatusFn,
    locator_new: LocatorNewFn,
    locate_start: LocateStartFn,
    locate_poll: LocatePollFn,
    locate_cancel: LocateCancelFn,
    locator_error: LocatorErrorFn,
    locator_free: LocatorFreeFn,
    #[cfg(seed_lod)]
    surface_new: SurfaceNewFn,
    #[cfg(seed_lod)]
    surface_request: SurfaceRequestFn,
    #[cfg(seed_lod)]
    surface_poll: SurfacePollFn,
    #[cfg(seed_lod)]
    surface_error: SurfaceErrorFn,
    #[cfg(seed_lod)]
    surface_biome: SurfaceBiomeFn,
    #[cfg(seed_lod)]
    surface_free: SurfaceFreeFn,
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
            lan_open: symbol!("tw_lan_open", LanOpenFn),
            lan_close: symbol!("tw_lan_close", LanCloseFn),
            lan_set: symbol!("tw_lan_set", LanSetFn),
            lan_status: symbol!("tw_lan_status", LanStatusFn),
            locator_new: symbol!("tw_locator_new", LocatorNewFn),
            locate_start: symbol!("tw_locate_start", LocateStartFn),
            locate_poll: symbol!("tw_locate_poll", LocatePollFn),
            locate_cancel: symbol!("tw_locate_cancel", LocateCancelFn),
            locator_error: symbol!("tw_locator_error", LocatorErrorFn),
            locator_free: symbol!("tw_locator_free", LocatorFreeFn),
            #[cfg(seed_lod)]
            surface_new: symbol!("tw_surface_new", SurfaceNewFn),
            #[cfg(seed_lod)]
            surface_request: symbol!("tw_surface_request", SurfaceRequestFn),
            #[cfg(seed_lod)]
            surface_poll: symbol!("tw_surface_poll", SurfacePollFn),
            #[cfg(seed_lod)]
            surface_error: symbol!("tw_surface_error", SurfaceErrorFn),
            #[cfg(seed_lod)]
            surface_biome: symbol!("tw_surface_biome", SurfaceBiomeFn),
            #[cfg(seed_lod)]
            surface_free: symbol!("tw_surface_free", SurfaceFreeFn),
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
        read_text(|buf, len| unsafe { (self.api.error)(self.ptr.as_ptr(), buf, len) })
    }

    pub(crate) fn lan_open(&self, port: u16) -> Result<u16, i32> {
        let bound = unsafe { (self.api.lan_open)(self.ptr.as_ptr(), port) };
        u16::try_from(bound).map_err(|_| bound)
    }

    pub(crate) fn lan_close(&self) {
        unsafe { (self.api.lan_close)(self.ptr.as_ptr()) }
    }

    pub(crate) fn lan_set(&self, guest_commands: bool, force_game_mode: bool) {
        unsafe { (self.api.lan_set)(self.ptr.as_ptr(), guest_commands, force_game_mode) }
    }

    pub(crate) fn lan_status(&self) -> LanStatus {
        let mut out = TwLanStatus {
            port: -1,
            guest_commands: 0,
            force_game_mode: 1,
        };
        if unsafe { (self.api.lan_status)(self.ptr.as_ptr(), &mut out) } != 0 {
            return LanStatus::CLOSED;
        }
        LanStatus {
            port: u16::try_from(out.port).ok(),
            guest_commands: out.guest_commands != 0,
            force_game_mode: out.force_game_mode != 0,
        }
    }
}

fn read_text(call: impl Fn(*mut u8, usize) -> usize) -> String {
    let mut buf = vec![0u8; 512];
    let len = call(buf.as_mut_ptr(), buf.len());
    if len > buf.len() {
        buf.resize(len, 0);
        call(buf.as_mut_ptr(), buf.len());
    }
    buf.truncate(len);
    String::from_utf8_lossy(&buf).into_owned()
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

pub(crate) struct Locator {
    api: &'static Api,
    ptr: std::ptr::NonNull<TwLocator>,
}

unsafe impl Send for Locator {}
unsafe impl Sync for Locator {}

impl Locator {
    pub(crate) fn new(options: &str) -> Result<Locator, String> {
        let api = api()?;
        let ptr = unsafe { (api.locator_new)(options.as_ptr(), options.len()) };
        let ptr = std::ptr::NonNull::new(ptr).ok_or_else(|| {
            crate::log_error!("locate", "tw_locator_new refused its options");
            crate::lang::tr!("singleplayer.bad_locator").to_owned()
        })?;
        Ok(Locator { api, ptr })
    }

    pub(crate) fn start(&self, query: &str, dimension: u32, at: [i32; 3]) -> bool {
        unsafe {
            (self.api.locate_start)(
                self.ptr.as_ptr(),
                query.as_ptr(),
                query.len(),
                dimension,
                at[0],
                at[1],
                at[2],
            ) == 0
        }
    }

    pub(crate) fn poll(&self) -> (i32, TwLocateResult) {
        let mut out = TwLocateResult::default();
        let code = unsafe { (self.api.locate_poll)(self.ptr.as_ptr(), &mut out) };
        (code, out)
    }

    pub(crate) fn cancel(&self) {
        unsafe { (self.api.locate_cancel)(self.ptr.as_ptr()) }
    }

    pub(crate) fn error(&self) -> String {
        read_text(|buf, len| unsafe { (self.api.locator_error)(self.ptr.as_ptr(), buf, len) })
    }
}

impl Drop for Locator {
    fn drop(&mut self) {
        unsafe { (self.api.locator_free)(self.ptr.as_ptr()) }
    }
}

#[cfg(seed_lod)]
pub(crate) struct Surface {
    api: &'static Api,
    ptr: std::ptr::NonNull<TwSurface>,
}

#[cfg(seed_lod)]
unsafe impl Send for Surface {}
#[cfg(seed_lod)]
unsafe impl Sync for Surface {}

#[cfg(seed_lod)]
impl Surface {
    pub(crate) fn new(options: &str) -> Result<Surface, String> {
        let api = api()?;
        let ptr = unsafe { (api.surface_new)(options.as_ptr(), options.len()) };
        let ptr = std::ptr::NonNull::new(ptr).ok_or("tw_surface_new refused its options")?;
        Ok(Surface { api, ptr })
    }

    pub(crate) fn request(&self, tile: TwSurfaceTile) {
        unsafe {
            (self.api.surface_request)(self.ptr.as_ptr(), tile.x, tile.z, tile.step, tile.size)
        };
    }

    pub(crate) fn poll(
        &self,
        cap: usize,
    ) -> Result<Option<(TwSurfaceTile, Vec<TwSurfacePoint>)>, String> {
        let mut tile = TwSurfaceTile::default();
        let mut points = vec![TwSurfacePoint::default(); cap];
        match unsafe {
            (self.api.surface_poll)(self.ptr.as_ptr(), &mut tile, points.as_mut_ptr(), cap)
        } {
            0 => Ok(None),
            1 => {
                points.truncate((tile.size * tile.size) as usize);
                Ok(Some((tile, points)))
            }
            _ => Err(self.error()),
        }
    }

    fn error(&self) -> String {
        let mut buf = [0u8; 512];
        let len =
            unsafe { (self.api.surface_error)(self.ptr.as_ptr(), buf.as_mut_ptr(), buf.len()) };
        String::from_utf8_lossy(&buf[..len.min(buf.len())]).into_owned()
    }

    pub(crate) fn biome(&self, id: u32) -> Option<String> {
        let mut buf = [0u8; 128];
        let len =
            unsafe { (self.api.surface_biome)(self.ptr.as_ptr(), id, buf.as_mut_ptr(), buf.len()) };
        (len > 0).then(|| String::from_utf8_lossy(&buf[..len.min(buf.len())]).into_owned())
    }
}

#[cfg(seed_lod)]
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe { (self.api.surface_free)(self.ptr.as_ptr()) }
    }
}
