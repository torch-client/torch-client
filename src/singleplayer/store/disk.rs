use std::collections::BTreeSet;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufWriter, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde_json::Value;

#[cfg(any(test, target_os = "android"))]
use super::java_trim;
use super::{
    K_NAME, WORLD_FILE, WorldSettings, WorldSummary, available_or_fallback, check_folder, compare,
    edited, new_summary, parse, write_fields,
};

const WORLD_TEMP: &str = "world.json.tmp";
const ICON_FILE: &str = "icon.png";
const LOCK_FILE: &str = "session.lock";
const LOCK_CONTENT: &str = "\u{2603}";
const DELETE_ATTEMPTS: u32 = 5;
const DELETE_RETRY: std::time::Duration = std::time::Duration::from_millis(500);

pub(crate) fn saves_dir() -> PathBuf {
    crate::platform::storage::dir().join("saves")
}

pub(crate) fn backups_dir() -> PathBuf {
    crate::platform::storage::dir().join("backups")
}

pub(crate) fn world_dir(folder: &str) -> PathBuf {
    saves_dir().join(folder)
}

pub(crate) fn scan() -> Vec<WorldSummary> {
    scan_in(&saves_dir())
}

fn scan_in(root: &Path) -> Vec<WorldSummary> {
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Vec::new(),
        Err(e) => {
            crate::log_warn!("worlds", "could not list {}: {e}", root.display());
            return Vec::new();
        }
    };
    let mut worlds = Vec::new();
    for entry in entries.flatten() {
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Some(folder) = entry.file_name().to_str().map(str::to_string) else {
            crate::log_warn!(
                "worlds",
                "skipping {}: the folder name is not UTF-8",
                entry.path().display()
            );
            continue;
        };
        if !entry.path().join(WORLD_FILE).is_file() {
            continue;
        }
        match read_in(root, &folder) {
            Ok(summary) => worlds.push(summary),
            Err(e) => crate::log_warn!("worlds", "skipping {folder}: {e}"),
        }
    }
    worlds.sort_by(compare);
    worlds
}

pub(crate) fn read(folder: &str) -> Result<WorldSummary, String> {
    check_folder(folder)?;
    read_in(&saves_dir(), folder)
}

fn read_in(root: &Path, folder: &str) -> Result<WorldSummary, String> {
    let dir = root.join(folder);
    let text = std::fs::read_to_string(dir.join(WORLD_FILE))
        .map_err(|e| format!("could not read {WORLD_FILE}: {e}"))?;
    let mut summary = parse(folder, &text)?;
    summary.locked = is_locked(&dir);
    let icon = dir.join(ICON_FILE);
    summary.icon = icon.is_file().then_some(icon);
    Ok(summary)
}

fn edit_world_json(
    dir: &Path,
    must_exist: bool,
    edit: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Result<(), String> {
    let existing = std::fs::read_to_string(dir.join(WORLD_FILE))
        .map_err(|e| format!("could not read {WORLD_FILE}: {e}"));
    let text = edited(existing, must_exist, edit)?;
    write_atomic(dir, &text).map_err(|e| format!("could not write {WORLD_FILE}: {e}"))
}

fn write_atomic(dir: &Path, text: &str) -> std::io::Result<()> {
    crate::platform::storage::write_through(&dir.join(WORLD_TEMP), &dir.join(WORLD_FILE), text)
}

pub(crate) fn available_folder(name: &str) -> String {
    let root = saves_dir();
    if let Err(e) = std::fs::create_dir_all(&root) {
        crate::log_error!("worlds", "could not create {}: {e}", root.display());
    }
    available_folder_or_fallback(&root, name)
}

fn available_folder_or_fallback(root: &Path, name: &str) -> String {
    available_or_fallback(name, &|candidate| {
        let path = root.join(candidate);
        match std::fs::create_dir(&path) {
            Ok(()) => {
                let _ = std::fs::remove_dir(&path);
                Ok(true)
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(false),
            Err(e) => Err(e),
        }
    })
}

pub(crate) fn create(settings: &WorldSettings, folder_base: &str) -> Result<WorldSummary, String> {
    create_named(&saves_dir(), settings, folder_base)
}

#[cfg(test)]
fn create_in(root: &Path, settings: &WorldSettings) -> Result<WorldSummary, String> {
    create_named(root, settings, &settings.name)
}

fn new_world_dir(root: &Path, base: &str) -> Result<(String, PathBuf), String> {
    std::fs::create_dir_all(root).map_err(|e| format!("Could not create the saves folder: {e}"))?;
    let folder = available_folder_or_fallback(root, base);
    let dir = root.join(&folder);
    std::fs::create_dir(&dir).map_err(|e| format!("Could not create the world folder: {e}"))?;
    Ok((folder, dir))
}

fn create_named(
    root: &Path,
    settings: &WorldSettings,
    folder_base: &str,
) -> Result<WorldSummary, String> {
    let (folder, dir) = new_world_dir(root, folder_base)?;
    let summary = new_summary(folder, settings);
    if let Err(e) = save_in(root, &summary) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    Ok(summary)
}

pub(crate) fn save(summary: &WorldSummary) -> Result<(), String> {
    save_in(&saves_dir(), summary)
}

fn save_in(root: &Path, summary: &WorldSummary) -> Result<(), String> {
    check_folder(&summary.folder)?;
    let dir = root.join(&summary.folder);
    if !dir.is_dir() {
        return Err("The world folder no longer exists.".to_string());
    }
    edit_world_json(&dir, false, |map| write_fields(map, summary))
}

pub(crate) fn rename(folder: &str, new_name: &str) -> Result<(), String> {
    rename_in(&saves_dir(), folder, new_name)
}

fn rename_in(root: &Path, folder: &str, new_name: &str) -> Result<(), String> {
    let _lock = SessionLock::take_in(root, folder)?;
    edit_world_json(&root.join(folder), true, |map| {
        map.insert(K_NAME.into(), Value::String(new_name.to_string()));
    })
}

pub(super) fn start_measure(folder: String) {
    let dir = world_dir(&folder);
    let spawned =
        std::thread::Builder::new()
            .name("world-size".into())
            .spawn(move || match dir_size(&dir) {
                Ok(bytes) => super::set_measured(&folder, bytes),
                Err(e) => crate::log_warn!("worlds", "could not measure {}: {e}", dir.display()),
            });
    if let Err(e) = spawned {
        crate::log_warn!("worlds", "could not start measuring a world: {e}");
    }
}

fn dir_size(dir: &Path) -> std::io::Result<u64> {
    let mut total = 0;
    let mut pending = vec![dir.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                total += entry.metadata()?.len();
            }
        }
    }
    Ok(total)
}

pub(crate) fn delete(folder: &str) -> Result<(), String> {
    delete_in(&saves_dir(), folder)
}

fn delete_in(root: &Path, folder: &str) -> Result<(), String> {
    let lock = SessionLock::take_in(root, folder)?;
    let dir = root.join(folder);
    let mut attempt = 1;
    loop {
        match clear_except_lock(&dir) {
            Ok(()) => break,
            Err(e) if attempt < DELETE_ATTEMPTS => {
                crate::log_warn!(
                    "worlds",
                    "failed to delete {folder} (attempt {attempt}): {e}"
                );
                std::thread::sleep(DELETE_RETRY);
                attempt += 1;
            }
            Err(e) => return Err(format!("Could not delete the world: {e}")),
        }
    }
    drop(lock);
    match std::fs::remove_file(dir.join(LOCK_FILE)) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(format!("Could not delete the world: {e}")),
    }
    std::fs::remove_dir(&dir).map_err(|e| format!("Could not delete the world: {e}"))
}

fn clear_except_lock(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_name() == LOCK_FILE {
            continue;
        }
        if entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())?;
        } else {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}

pub(crate) fn reset_icon(folder: &str) -> Result<(), String> {
    reset_icon_in(&saves_dir(), folder)
}

fn reset_icon_in(root: &Path, folder: &str) -> Result<(), String> {
    let _lock = SessionLock::take_in(root, folder)?;
    match std::fs::remove_file(root.join(folder).join(ICON_FILE)) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("Could not delete the icon: {e}")),
    }
}

pub(crate) fn backup(folder: &str) -> Result<u64, String> {
    backup_in(&saves_dir(), &backups_dir(), folder)
}

fn backup_in(root: &Path, backups: &Path, folder: &str) -> Result<u64, String> {
    let _lock = SessionLock::take_in(root, folder)?;
    std::fs::create_dir_all(backups)
        .map_err(|e| format!("Could not create the backups folder: {e}"))?;
    let stamp = crate::platform::screenshot::timestamp(crate::platform::screenshot::epoch_secs())
        .replace('.', "-");
    let (path, file) = create_free(backups, &format!("{stamp}_{folder}"), ".zip")?;
    write_world(&root.join(folder), folder, file).inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })
}

fn create_free(dir: &Path, name: &str, ext: &str) -> Result<(PathBuf, File), String> {
    for n in 0u32.. {
        let candidate = if n == 0 {
            format!("{name}{ext}")
        } else {
            format!("{name} ({n}){ext}")
        };
        let path = dir.join(candidate);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("Could not create {}: {e}", path.display())),
        }
    }
    unreachable!("u32 names run out")
}

#[cfg(target_os = "android")]
pub(crate) fn export(folder: &str, out: impl Write) -> Result<u64, String> {
    let root = saves_dir();
    let _lock = SessionLock::take_in(&root, folder)?;
    write_world(&root.join(folder), folder, out)
}

fn write_world(dir: &Path, folder: &str, out: impl Write) -> Result<u64, String> {
    let mut zip = crate::util::zip::Writer::new(BufWriter::new(out));
    let mut pending = vec![folder.to_string()];
    while let Some(inside) = pending.pop() {
        let on_disk = dir.join(
            inside
                .strip_prefix(folder)
                .unwrap_or_default()
                .trim_start_matches('/'),
        );
        let mut children: Vec<_> = std::fs::read_dir(&on_disk)
            .and_then(|list| list.collect::<std::io::Result<Vec<_>>>())
            .map_err(|e| format!("Could not list {}: {e}", on_disk.display()))?;
        children.sort_by_key(std::fs::DirEntry::file_name);
        for child in children {
            let Some(name) = child.file_name().to_str().map(str::to_string) else {
                crate::log_warn!(
                    "worlds",
                    "left out of the archive, not UTF-8: {}",
                    child.path().display()
                );
                continue;
            };
            let at_top = inside == folder;
            if at_top && (name == LOCK_FILE || name == WORLD_TEMP) {
                continue;
            }
            let path = format!("{inside}/{name}");
            let kind = child
                .file_type()
                .map_err(|e| format!("Could not read {path}: {e}"))?;
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file() {
                let data = std::fs::read(child.path())
                    .map_err(|e| format!("Could not read {path}: {e}"))?;
                zip.add(&path, &data)?;
            }
        }
    }
    zip.finish().map(|(_, len)| len)
}

#[cfg(target_os = "android")]
pub(crate) fn import(archive: &Path) -> Result<WorldSummary, String> {
    import_in(&saves_dir(), archive)
}

#[cfg(any(test, target_os = "android"))]
fn import_in(root: &Path, archive: &Path) -> Result<WorldSummary, String> {
    use crate::util::zip;

    let mut file = File::open(archive).map_err(|e| format!("Could not open the archive: {e}"))?;
    let entries =
        zip::entries_in(&mut file).map_err(|e| format!("Not a readable zip archive: {e}"))?;
    let (prefix, meta) = entries
        .iter()
        .filter_map(|e| Some((e.name.strip_suffix(WORLD_FILE)?, e)))
        .filter(|(prefix, _)| {
            prefix.is_empty() || (prefix.ends_with('/') && prefix.matches('/').count() == 1)
        })
        .min_by_key(|(prefix, _)| prefix.len())
        .ok_or_else(|| format!("This archive holds no world: it has no {WORLD_FILE}."))?;
    let text = String::from_utf8(zip::read_in(&mut file, meta)?)
        .map_err(|_| format!("{WORLD_FILE} is not UTF-8"))?;
    let settings = parse("", &text)?.settings;

    let base = match java_trim(&settings.name) {
        "" => prefix.trim_end_matches('/'),
        name => name,
    };
    let (folder, dir) = new_world_dir(root, base)?;
    let unpacked = (|| {
        for entry in &entries {
            let Some(inside) = entry.name.strip_prefix(prefix) else {
                continue;
            };
            if inside.is_empty()
                || inside.ends_with('/')
                || [LOCK_FILE, WORLD_TEMP, WORLD_FILE].contains(&inside)
            {
                continue;
            }
            let target = dir.join(safe_relative(inside)?);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Could not create {inside}: {e}"))?;
            }
            let data = zip::read_in(&mut file, entry)
                .map_err(|e| format!("Could not read {inside}: {e}"))?;
            std::fs::write(&target, data).map_err(|e| format!("Could not write {inside}: {e}"))?;
        }
        write_atomic(&dir, &text).map_err(|e| format!("Could not write {WORLD_FILE}: {e}"))
    })();
    if let Err(e) = unpacked {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e);
    }
    read_in(root, &folder)
}

#[cfg(any(test, target_os = "android"))]
fn safe_relative(inside: &str) -> Result<PathBuf, String> {
    let mut out = PathBuf::new();
    for part in inside.split('/') {
        if part.is_empty() || part == "." || part == ".." || part.contains(['\\', '\0', ':']) {
            return Err(format!("The archive holds an unsafe path: {inside:?}"));
        }
        out.push(part);
    }
    Ok(out)
}

fn is_locked(dir: &Path) -> bool {
    if HELD
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(dir)
    {
        return true;
    }
    let file = match OpenOptions::new().write(true).open(dir.join(LOCK_FILE)) {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::PermissionDenied => return true,
        Err(e) if e.kind() == ErrorKind::NotFound => return false,
        Err(e) => {
            crate::log_warn!(
                "worlds",
                "could not open {}: {e}",
                dir.join(LOCK_FILE).display()
            );
            return false;
        }
    };
    match file.try_lock() {
        Ok(()) => false,
        Err(TryLockError::WouldBlock) => true,
        Err(TryLockError::Error(e)) if e.kind() == ErrorKind::Unsupported => false,
        Err(TryLockError::Error(e)) => {
            crate::log_warn!(
                "worlds",
                "could not test {}: {e}",
                dir.join(LOCK_FILE).display()
            );
            false
        }
    }
}

static HELD: std::sync::Mutex<BTreeSet<PathBuf>> = std::sync::Mutex::new(BTreeSet::new());

pub(crate) struct SessionLock {
    file: File,
    dir: PathBuf,
}

impl SessionLock {
    pub fn take(folder: &str) -> Result<SessionLock, String> {
        Self::take_in(&saves_dir(), folder)
    }

    fn take_in(root: &Path, folder: &str) -> Result<SessionLock, String> {
        check_folder(folder)?;
        let dir = root.join(folder);
        if !dir.is_dir() {
            return Err("The world folder no longer exists.".to_string());
        }
        if !HELD
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(dir.clone())
        {
            return Err("This world is already open.".to_string());
        }
        Self::lock_file(folder, &dir)
            .map(|file| SessionLock {
                file,
                dir: dir.clone(),
            })
            .inspect_err(|_| {
                HELD.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(&dir);
            })
    }

    fn lock_file(folder: &str, dir: &Path) -> Result<File, String> {
        let mut file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(dir.join(LOCK_FILE))
            .map_err(|e| format!("Could not open {LOCK_FILE}: {e}"))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err("This world is already open.".to_string()),
            Err(TryLockError::Error(e)) if e.kind() == ErrorKind::Unsupported => {
                crate::log_info!(
                    "worlds",
                    "file locks are not supported here; {folder} is open without one"
                );
            }
            Err(TryLockError::Error(e)) => return Err(format!("Could not lock the world: {e}")),
        }
        file.write_all(LOCK_CONTENT.as_bytes())
            .and_then(|()| file.sync_all())
            .map_err(|e| format!("Could not write {LOCK_FILE}: {e}"))?;
        Ok(file)
    }
}

impl Drop for SessionLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
        HELD.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.dir);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{FALLBACK_FOLDER, GameMode, MAX_FILE_NAME};
    use super::*;

    struct TempRoot(PathBuf);

    impl TempRoot {
        fn new(tag: &str) -> TempRoot {
            let path =
                std::env::temp_dir().join(format!("mc-worlds-test-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            TempRoot(path)
        }
    }

    impl Drop for TempRoot {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn available_folder_sanitises_like_file_util() {
        let root = TempRoot::new("names");
        let name = |n: &str| available_folder_or_fallback(&root.0, n);
        assert_eq!(name("a/b:c.d\"e"), "a_b_c_d_e");
        assert_eq!(name("  My World  "), "My World");
        assert_eq!(name("CON"), "_CON_");
        assert_eq!(name("lpt3"), "_lpt3_");
        assert_eq!(name("COM10"), "COM10");
        assert_eq!(name("   "), FALLBACK_FOLDER);
        assert_eq!(name(&"x".repeat(300)).len(), MAX_FILE_NAME);

        std::fs::create_dir(root.0.join("World")).unwrap();
        assert_eq!(name("World"), "World (1)");
        std::fs::create_dir(root.0.join("World (1)")).unwrap();
        assert_eq!(name("World"), "World (2)");
        assert!(!root.0.join("World (2)").exists());
    }

    #[test]
    fn save_and_rename_keep_unknown_fields_on_disk() {
        let root = TempRoot::new("disk");
        let summary = super::super::tests::sample();
        let dir = root.0.join(&summary.folder);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(WORLD_FILE), r#"{"futureField":[1,2]}"#).unwrap();

        save_in(&root.0, &summary).unwrap();
        rename_in(&root.0, &summary.folder, "Renamed").unwrap();

        let json: Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join(WORLD_FILE)).unwrap()).unwrap();
        assert_eq!(json["futureField"], serde_json::json!([1, 2]));
        let scanned = scan_in(&root.0);
        assert_eq!(scanned.len(), 1);
        assert_eq!(scanned[0].settings.name, "Renamed");
        assert_eq!(scanned[0].settings.game_mode, GameMode::Creative);
        assert!(!scanned[0].locked);
    }

    #[test]
    fn session_lock_is_exclusive_and_blocks_delete() {
        let root = TempRoot::new("lock");
        let created = create_in(
            &root.0,
            &WorldSettings {
                name: "Locked".into(),
                ..WorldSettings::default()
            },
        )
        .unwrap();
        let lock = SessionLock::take_in(&root.0, &created.folder).unwrap();
        assert!(is_locked(&root.0.join(&created.folder)));
        assert!(SessionLock::take_in(&root.0, &created.folder).is_err());
        assert!(delete_in(&root.0, &created.folder).is_err());
        drop(lock);
        assert!(!is_locked(&root.0.join(&created.folder)));
        delete_in(&root.0, &created.folder).unwrap();
        assert!(!root.0.join(&created.folder).exists());
    }

    #[test]
    fn an_exported_world_imports_back() {
        let from = TempRoot::new("export-from");
        let to = TempRoot::new("export-to");
        let settings = WorldSettings {
            name: "Trip".into(),
            ..WorldSettings::default()
        };
        let world = create_in(&from.0, &settings).unwrap();
        let dir = from.0.join(&world.folder);
        std::fs::create_dir_all(dir.join("region")).unwrap();
        std::fs::write(dir.join("region/r.0.0.stlr"), [9u8; 3000]).unwrap();
        let lock = SessionLock::take_in(&from.0, &world.folder).unwrap();
        drop(lock);

        let archive = from.0.join("trip.zip");
        write_world(&dir, &world.folder, File::create(&archive).unwrap()).unwrap();
        let back = import_in(&to.0, &archive).unwrap();
        assert_eq!(back.settings.name, "Trip");
        let new_dir = to.0.join(&back.folder);
        assert_eq!(
            std::fs::read(new_dir.join("region/r.0.0.stlr")).unwrap(),
            [9u8; 3000]
        );
        assert!(!new_dir.join(LOCK_FILE).exists());

        let again = import_in(&to.0, &archive).unwrap();
        assert_ne!(again.folder, back.folder);
    }

    #[test]
    fn an_archive_without_a_world_is_refused() {
        let root = TempRoot::new("import-none");
        let archive = root.0.join("pack.zip");
        let mut zip = crate::util::zip::Writer::new(File::create(&archive).unwrap());
        zip.add("pack.mcmeta", b"{}").unwrap();
        zip.finish().unwrap();
        let saves = root.0.join("saves");
        assert!(import_in(&saves, &archive).is_err());
        assert!(scan_in(&saves).is_empty());
    }

    #[test]
    fn backups_in_one_second_get_their_own_names() {
        let root = TempRoot::new("backup");
        let saves = root.0.join("saves");
        let backups = root.0.join("backups");
        let world = create_in(&saves, &WorldSettings::default()).unwrap();
        backup_in(&saves, &backups, &world.folder).unwrap();
        backup_in(&saves, &backups, &world.folder).unwrap();
        assert_eq!(std::fs::read_dir(&backups).unwrap().count(), 2);
    }

    #[test]
    fn archive_paths_cannot_leave_the_world() {
        for bad in ["../x", "a/../b", "a//b", "/abs", "C:x", "a\\b", "."] {
            assert!(safe_relative(bad).is_err(), "{bad}");
        }
        assert_eq!(
            safe_relative("region/r.0.0").unwrap(),
            Path::new("region").join("r.0.0")
        );
    }

    #[test]
    fn a_held_world_cannot_be_taken_again_in_process() {
        let root = TempRoot::new("held");
        let world = create_in(&root.0, &WorldSettings::default()).unwrap();
        let lock = SessionLock::take_in(&root.0, &world.folder).unwrap();
        assert!(SessionLock::take_in(&root.0, &world.folder).is_err());
        assert!(is_locked(&root.0.join(&world.folder)));
        drop(lock);
        assert!(SessionLock::take_in(&root.0, &world.folder).is_ok());
    }
}
