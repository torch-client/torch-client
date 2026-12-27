use std::fs::{File, OpenOptions, TryLockError};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::platform::time::{UNIX_EPOCH, local_secs, unix_time};

struct Log {
    path: PathBuf,
    file: Option<File>,
    _lock: File,
}

static LOG: Mutex<Option<Log>> = Mutex::new(None);
static EVERYTHING: AtomicBool = AtomicBool::new(false);

const SLOTS: u32 = 8;

pub(crate) fn start() {
    set_everything(crate::gui::saved_log_everything());
    let dir = crate::platform::storage::logs_dir();
    if let Err(e) = std::fs::create_dir_all(&dir) {
        crate::log_warn!("log", "could not create {}: {e}", dir.display());
        return;
    }
    let mut mine: Option<(u32, Log)> = None;
    for slot in 1..=SLOTS {
        let name = if slot == 1 {
            "session".to_owned()
        } else {
            format!("session-{slot}")
        };
        let path = dir.join(format!("{name}.log"));
        if mine.is_some() && !path.exists() {
            continue;
        }
        let Some(lock) = claim(&dir.join(format!("{name}.lock"))) else {
            continue;
        };
        if path.exists() {
            let archive = free_name(&dir, &date_of(&path));
            if let Err(e) = std::fs::rename(&path, &archive) {
                crate::log_warn!("log", "could not archive {}: {e}", path.display());
                continue;
            }
        }
        if mine.is_none() {
            mine = Some((
                slot,
                Log {
                    path,
                    file: None,
                    _lock: lock,
                },
            ));
        }
    }
    let Some((slot, log)) = mine else {
        crate::log_warn!("log", "no log file is free in {}", dir.display());
        return;
    };
    *LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(log);
    if slot == 1 {
        let _ = std::thread::Builder::new()
            .name("log-archive".to_owned())
            .spawn(move || compress_all(&dir));
    }
}

pub(crate) fn set_everything(on: bool) {
    EVERYTHING.store(on, Ordering::Relaxed);
}

pub(crate) fn everything() -> bool {
    EVERYTHING.load(Ordering::Relaxed)
}

pub(crate) fn chat(text: &str) {
    let text = strip_codes(text);
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if everything() {
        write(&mut log, &format!("[CHAT] {text}"));
    } else {
        write(&mut log, &text);
    }
}

pub(crate) fn line(text: &str) {
    if everything() {
        write(&mut LOG.lock().unwrap_or_else(|e| e.into_inner()), text);
    }
}

pub(crate) fn try_line(text: &str) {
    if everything()
        && let Ok(mut log) = LOG.try_lock()
    {
        write(&mut log, text);
    }
}

fn write(slot: &mut Option<Log>, text: &str) {
    let Some(log) = slot.as_mut() else {
        return;
    };
    if log.file.is_none() {
        match File::create(&log.path) {
            Ok(file) => log.file = Some(file),
            Err(_) => {
                *slot = None;
                return;
            }
        }
    }
    if let Some(file) = &mut log.file {
        let t = local_secs(unix_time().as_secs() as i64).rem_euclid(86_400);
        let line = format!(
            "[{:02}:{:02}:{:02}] {text}\n",
            t / 3600,
            t / 60 % 60,
            t % 60
        );
        let _ = file.write_all(line.as_bytes());
    }
}

fn strip_codes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

pub(crate) fn claim(path: &Path) -> Option<File> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(TryLockError::Error(e)) if e.kind() == ErrorKind::Unsupported => Some(file),
        Err(_) => None,
    }
}

fn date_of(path: &Path) -> String {
    let secs = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .unwrap_or_else(unix_time)
        .as_secs() as i64;
    let (y, m, d) = crate::util::calendar::civil_from_days(local_secs(secs).div_euclid(86_400));
    format!("{y:04}-{m:02}-{d:02}")
}

fn free_name(dir: &Path, date: &str) -> PathBuf {
    let mut n = 1u32;
    loop {
        let path = dir.join(format!("{date}-{n}.log"));
        if !path.exists() && !dir.join(format!("{date}-{n}.log.gz")).exists() {
            return path;
        }
        n += 1;
    }
}

fn is_archive(name: &str) -> bool {
    name.strip_suffix(".log").is_some_and(|stem| {
        let parts: Vec<&str> = stem.split('-').collect();
        parts.len() == 4
            && parts
                .iter()
                .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
    })
}

fn compress_all(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if !entry.file_name().to_str().is_some_and(is_archive) {
            continue;
        }
        let path = entry.path();
        if let Err(e) = compress(&path) {
            crate::log_warn!("log", "could not compress {}: {e}", path.display());
        }
    }
}

fn compress(path: &Path) -> std::io::Result<()> {
    let part = path.with_extension("log.gz.part");
    let mut from = File::open(path)?;
    let mut gz = flate2::write::GzEncoder::new(File::create(&part)?, flate2::Compression::best());
    std::io::copy(&mut from, &mut gz)?;
    gz.finish()?.sync_all()?;
    drop(from);
    std::fs::rename(&part, path.with_extension("log.gz"))?;
    std::fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_codes_are_stripped() {
        assert_eq!(strip_codes("§a§lBob§r: hi"), "Bob: hi");
        assert_eq!(strip_codes("end§"), "end");
    }

    #[test]
    fn only_our_own_archives_are_compressed() {
        assert!(is_archive("2026-12-10-1.log"));
        assert!(!is_archive("2026-12-10-1.log.gz"));
        assert!(!is_archive("session-2.log"));
        assert!(!is_archive("latest.1.log"));
    }
}
