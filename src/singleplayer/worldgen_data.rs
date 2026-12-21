#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::{Component, PathBuf};

use crate::platform::assets;
#[cfg(not(target_arch = "wasm32"))]
use crate::platform::storage;

struct Set {
    name: &'static str,
    base: &'static str,
    dirs: &'static [&'static str],
}

const WORLDGEN: Set = Set {
    name: "worldgen",
    base: "worldgen",
    dirs: &[
        "worldgen/density_function",
        "worldgen/material_condition",
        "worldgen/material_rule",
        "worldgen/noise",
        "worldgen/noise_settings",
    ],
};

const STRUCTURE: Set = Set {
    name: "structure",
    base: "structure",
    dirs: &["structure"],
};

const SETS: [&Set; 2] = [&WORLDGEN, &STRUCTURE];

#[cfg(not(target_arch = "wasm32"))]
const DATA_KEY: &str = "data/minecraft/";

pub(crate) enum Error {
    Missing(&'static str),
    Io(String),
}

pub(crate) struct Folders {
    pub(crate) worldgen: PathBuf,
    pub(crate) structure: PathBuf,
    #[cfg(target_arch = "wasm32")]
    pub(crate) packed: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ensure(structures: bool) -> Result<Folders, Error> {
    let structure = if structures {
        ensure_set(&STRUCTURE)?
    } else {
        target(&STRUCTURE)
    };
    Ok(Folders {
        worldgen: ensure_set(&WORLDGEN)?,
        structure,
    })
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn ensure(structures: bool) -> Result<Folders, Error> {
    Ok(Folders {
        worldgen: PathBuf::from("/data").join(WORLDGEN.name),
        structure: PathBuf::from("/data").join(STRUCTURE.name),
        packed: packed(if structures { &SETS } else { &SETS[..1] })?,
    })
}

#[cfg(target_arch = "wasm32")]
fn packed(sets: &[&Set]) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    for &set in sets {
        let files = collect(set)?;
        for (relative, bytes) in &files {
            let parts: Vec<&str> = relative
                .components()
                .filter_map(|c| c.as_os_str().to_str())
                .collect();
            let path = format!("{}/{}", set.name, parts.join("/"));
            for field in [path.as_bytes(), bytes.as_slice()] {
                let len = u32::try_from(field.len())
                    .map_err(|_| Error::Io(format!("{path} is too large to pack")))?;
                out.extend_from_slice(&len.to_le_bytes());
                out.extend_from_slice(field);
            }
        }
        crate::log_info!("worlds", "packed {} {} files", files.len(), set.name);
    }
    Ok(out)
}

pub(crate) fn available() -> bool {
    let data = crate::datapack_root();
    SETS.iter().all(|set| {
        extracted(set)
            || set
                .dirs
                .iter()
                .all(|dir| !assets::walk(data.join(dir)).is_empty())
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn extracted(set: &Set) -> bool {
    let target = target(set);
    !incomplete_marker(set).exists()
        && set.dirs.iter().all(|dir| {
            let inner = dir
                .strip_prefix(set.base)
                .unwrap_or(dir)
                .trim_start_matches('/');
            target.join(inner).is_dir()
        })
}

#[cfg(not(target_arch = "wasm32"))]
fn incomplete_marker(set: &Set) -> PathBuf {
    root(set).join(format!("{}.incomplete", crate::ASSET_VERSION))
}

#[cfg(target_arch = "wasm32")]
fn extracted(_: &Set) -> bool {
    false
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn install(entries: &[(String, Vec<u8>)]) -> Result<(), String> {
    for set in SETS {
        if extracted(set) {
            continue;
        }
        let base = format!("{DATA_KEY}{}/", set.base);
        let mut files = Vec::new();
        for &dir in set.dirs {
            let prefix = format!("{DATA_KEY}{dir}/");
            let before = files.len();
            for (key, bytes) in entries.iter().filter(|(key, _)| key.starts_with(&prefix)) {
                let relative = key
                    .strip_prefix(&base)
                    .map(Path::new)
                    .filter(|r| r.components().all(|c| matches!(c, Component::Normal(_))))
                    .ok_or_else(|| format!("unexpected jar entry {key}"))?;
                files.push((relative.to_path_buf(), bytes.clone()));
            }
            if files.len() == before {
                return Err(format!("the client jar has no data/minecraft/{dir}"));
            }
        }
        write_set(set, &files)?;
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn clear() -> Result<(), String> {
    let mut first_failure = None;
    for set in SETS {
        let root = root(set);
        match std::fs::remove_dir_all(&root) {
            Ok(()) => crate::log_info!("worlds", "deleted {}", root.display()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                first_failure.get_or_insert_with(|| format!("{}: {e}", root.display()));
            }
        }
    }
    first_failure.map_or(Ok(()), Err)
}

#[cfg(not(target_arch = "wasm32"))]
fn root(set: &Set) -> PathBuf {
    let root = storage::dir().join("singleplayer").join(set.name);
    std::path::absolute(&root).unwrap_or(root)
}

#[cfg(not(target_arch = "wasm32"))]
fn target(set: &Set) -> PathBuf {
    root(set).join(crate::ASSET_VERSION)
}

#[cfg(not(target_arch = "wasm32"))]
fn ensure_set(set: &Set) -> Result<PathBuf, Error> {
    if extracted(set) {
        return Ok(target(set));
    }
    let files = collect(set)?;
    write_set(set, &files).map_err(Error::Io)?;
    Ok(target(set))
}

#[cfg(not(target_arch = "wasm32"))]
fn write_set(set: &Set, files: &[(PathBuf, Vec<u8>)]) -> Result<(), String> {
    let root = root(set);
    let target = target(set);
    let marker = incomplete_marker(set);
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;

    let lock_path = root.join("extract.lock");
    let lock = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("{}: {e}", lock_path.display()))?;
    match lock.lock() {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::Unsupported => {}
        Err(e) => return Err(format!("{}: {e}", lock_path.display())),
    }
    if extracted(set) {
        return Ok(());
    }

    let stale_prefix = format!("{}.tmp-", crate::ASSET_VERSION);
    for entry in std::fs::read_dir(&root).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&stale_prefix))
        {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }

    std::fs::write(&marker, b"").map_err(|e| format!("{}: {e}", marker.display()))?;
    write_all(&target, files)?;
    std::fs::remove_file(&marker).map_err(|e| format!("{}: {e}", marker.display()))?;
    crate::log_info!(
        "worlds",
        "extracted {} {} files to {}",
        files.len(),
        set.name,
        target.display()
    );
    Ok(())
}

fn collect(set: &Set) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    let data = crate::datapack_root();
    let base = data.join(set.base);
    let mut out = Vec::new();
    for &dir in set.dirs {
        let paths = assets::walk(data.join(dir));
        if paths.is_empty() {
            return Err(Error::Missing(dir));
        }
        for path in paths {
            let relative = path
                .strip_prefix(&base)
                .ok()
                .filter(|r| r.components().all(|c| matches!(c, Component::Normal(_))))
                .ok_or_else(|| Error::Io(format!("unexpected asset path {}", path.display())))?;
            let bytes = assets::read(&path)
                .ok_or_else(|| Error::Io(format!("could not read {}", path.display())))?;
            out.push((relative.to_path_buf(), bytes.into_owned()));
        }
    }
    Ok(out)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_all(dir: &Path, files: &[(PathBuf, Vec<u8>)]) -> Result<(), String> {
    for (relative, bytes) in files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}
