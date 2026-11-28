use std::path::{Component, Path, PathBuf};

use crate::platform::{assets, storage};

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

const DATA_KEY: &str = "data/minecraft/";

pub(crate) enum Error {
    Missing(&'static str),
    Io(String),
}

pub(crate) struct Folders {
    pub(crate) worldgen: PathBuf,
    pub(crate) structure: PathBuf,
}

pub(crate) fn ensure() -> Result<Folders, Error> {
    Ok(Folders {
        worldgen: ensure_set(&WORLDGEN)?,
        structure: ensure_set(&STRUCTURE)?,
    })
}

pub(crate) fn available() -> bool {
    let data = crate::datapack_root();
    SETS.iter().all(|set| {
        target(set).is_dir()
            || set
                .dirs
                .iter()
                .all(|dir| !assets::walk(data.join(dir)).is_empty())
    })
}

pub(crate) fn install(entries: &[(String, Vec<u8>)]) -> Result<(), String> {
    for set in SETS {
        if target(set).is_dir() {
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

fn root(set: &Set) -> PathBuf {
    let root = storage::dir().join("singleplayer").join(set.name);
    std::path::absolute(&root).unwrap_or(root)
}

fn target(set: &Set) -> PathBuf {
    root(set).join(crate::ASSET_VERSION)
}

fn ensure_set(set: &Set) -> Result<PathBuf, Error> {
    let target = target(set);
    if target.is_dir() {
        return Ok(target);
    }
    let files = collect(set)?;
    write_set(set, &files).map_err(Error::Io)
}

fn write_set(set: &Set, files: &[(PathBuf, Vec<u8>)]) -> Result<PathBuf, String> {
    let root = root(set);
    let target = root.join(crate::ASSET_VERSION);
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
    let staged = root.join(format!(
        "{}.tmp-{}",
        crate::ASSET_VERSION,
        std::process::id()
    ));
    let written = write_all(&staged, files).and_then(|()| std::fs::rename(&staged, &target));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(&staged);
        if target.is_dir() {
            return Ok(target);
        }
        return Err(format!("{}: {e}", target.display()));
    }
    crate::log_info!(
        "worlds",
        "extracted {} {} files to {}",
        files.len(),
        set.name,
        target.display()
    );
    Ok(target)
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

fn write_all(dir: &Path, files: &[(PathBuf, Vec<u8>)]) -> std::io::Result<()> {
    for (relative, bytes) in files {
        let path = dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, bytes)?;
    }
    Ok(())
}
