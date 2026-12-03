#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
use crate::client::release;
use crate::client::release::Progress;
#[cfg(not(target_arch = "wasm32"))]
use crate::platform::storage;

#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_arch = "wasm32")]
pub(crate) use web::{start, supported};

#[cfg(not(target_arch = "wasm32"))]
const STAGED_SUFFIX: &str = ".new";

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Stage {
    Idle,
    Asking,
    Downloading,
    Installing,
    Done,
    Failed(String),
}

static STAGE: Mutex<Stage> = Mutex::new(Stage::Idle);
static PROGRESS: Progress = Progress::new();

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn asset_name() -> String {
    use std::env::consts::{ARCH, DLL_EXTENSION, OS};
    format!("torch_world-{OS}-{ARCH}.{DLL_EXTENSION}")
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn supported() -> bool {
    !cfg!(target_os = "android")
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn path() -> Option<PathBuf> {
    supported().then(|| {
        storage::dir()
            .join("singleplayer")
            .join(super::library::file_name())
    })
}

fn set_stage(stage: Stage) {
    *STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = stage;
}

pub(crate) fn stage() -> Stage {
    STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone()
}

pub(crate) fn progress() -> (u64, u64) {
    PROGRESS.get()
}

fn begin() -> bool {
    {
        let mut stage = STAGE
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !matches!(*stage, Stage::Idle | Stage::Failed(_)) {
            return false;
        }
        *stage = Stage::Asking;
    }
    PROGRESS.reset();
    true
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start() {
    if !begin() {
        return;
    }
    let started = std::thread::Builder::new()
        .name("world-library-install".into())
        .spawn(|| {
            set_stage(match install() {
                Ok(true) => Stage::Done,
                Ok(false) => Stage::Idle,
                Err(e) => {
                    crate::log_warn!("worlds", "installing the world library failed: {e}");
                    Stage::Failed(e)
                }
            });
        });
    if let Err(e) = started {
        set_stage(Stage::Failed(format!("Could not start the download: {e}")));
    }
}

pub(crate) fn cancel() {
    PROGRESS.cancel();
}

pub(crate) fn dismiss() {
    let mut stage = STAGE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if matches!(*stage, Stage::Failed(_)) {
        *stage = Stage::Idle;
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn install() -> Result<bool, String> {
    let Some(target) = path() else {
        return Err("This platform does not install the singleplayer library".to_owned());
    };
    let name = asset_name();
    let tag = format!("v{}", env!("CARGO_PKG_VERSION"));
    let asset = release::lookup(&release::tag_api(&tag), &name)?;

    set_stage(Stage::Downloading);
    let Some(bytes) = release::download(&asset, &name, &PROGRESS)? else {
        return Ok(false);
    };

    set_stage(Stage::Installing);
    store(&target, &bytes).map_err(|e| format!("Could not save {}: {e}", target.display()))?;
    drop(bytes);
    crate::log_info!(
        "worlds",
        "installed {name} from {} at {}",
        asset.tag,
        target.display()
    );
    if !super::library_ready() {
        return Err(format!(
            "{name} from {} does not open; the log says why",
            asset.tag
        ));
    }
    Ok(true)
}

#[cfg(not(target_arch = "wasm32"))]
fn store(target: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut staged = target.as_os_str().to_owned();
    staged.push(STAGED_SUFFIX);
    let staged = PathBuf::from(staged);
    let written = std::fs::write(&staged, bytes)
        .and_then(|()| restrict(&staged))
        .and_then(|()| std::fs::rename(&staged, target));
    if written.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    written
}

#[cfg(all(unix, not(target_arch = "wasm32")))]
fn restrict(path: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
}

#[cfg(all(not(unix), not(target_arch = "wasm32")))]
fn restrict(_: &std::path::Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_asset_name_follows_the_platform() {
        let name = asset_name();
        assert!(name.starts_with("torch_world-"));
        assert!(name.ends_with(std::env::consts::DLL_EXTENSION));
        if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
            assert_eq!(name, "torch_world-linux-x86_64.so");
        }
    }
}
