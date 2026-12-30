use std::sync::{Arc, Mutex, PoisonError};

use super::format::{self, Backing, Kind, Meta};

#[derive(Clone)]
pub(crate) struct Entry {
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    pub meta: Option<Meta>,
    pub unfinished: bool,
}

const PART: &str = ".part";

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn dir() -> std::path::PathBuf {
    crate::platform::storage::dir().join("replays")
}

struct Held {
    name: String,
    bytes: Arc<[u8]>,
    opened: bool,
}

static MEMORY: Mutex<Vec<Held>> = Mutex::new(Vec::new());

const MEMORY_LIMIT: usize = 64 << 20;

fn memory() -> std::sync::MutexGuard<'static, Vec<Held>> {
    MEMORY.lock().unwrap_or_else(PoisonError::into_inner)
}

fn hold(name: String, bytes: Vec<u8>, opened: bool) {
    let mut mem = memory();
    mem.retain(|held| held.name != name);
    let mut total = bytes.len() + mem.iter().map(|held| held.bytes.len()).sum::<usize>();
    mem.retain(|held| {
        let drop = total > MEMORY_LIMIT && held.opened;
        if drop {
            total -= held.bytes.len();
            crate::log_info!("replay", "dropped {} from memory to make room", held.name);
        }
        !drop
    });
    mem.push(Held {
        name,
        bytes: bytes.into(),
        opened,
    });
}

fn kind_of(name: &str) -> Option<(Kind, bool)> {
    match name.strip_suffix(PART) {
        Some(stem) => (Kind::of_name(stem) == Some(Kind::Mcpr)).then_some((Kind::Mcpr, true)),
        None => Kind::of_name(name).map(|k| (k, false)),
    }
}

pub(crate) fn scan() -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    #[cfg(not(target_arch = "wasm32"))]
    if let Ok(read) = std::fs::read_dir(dir()) {
        for item in read.flatten() {
            let name = item.file_name().to_string_lossy().into_owned();
            let Some((kind, part)) = kind_of(&name) else {
                continue;
            };
            if super::record::current_name().as_deref() == Some(name.trim_end_matches(PART)) {
                continue;
            }
            let size = item.metadata().map(|m| m.len()).unwrap_or(0);
            out.push(describe(name, kind, part, size, Backing::File(item.path())));
        }
    }
    for Held { name, bytes, .. } in memory().iter() {
        let Some((kind, part)) = kind_of(name) else {
            continue;
        };
        out.push(describe(
            name.clone(),
            kind,
            part,
            bytes.len() as u64,
            Backing::Memory(Arc::clone(bytes)),
        ));
    }
    out.sort_by(|a, b| {
        let date = |e: &Entry| e.meta.as_ref().map_or(0, |m| m.date_ms);
        date(b).cmp(&date(a)).then_with(|| a.name.cmp(&b.name))
    });
    out
}

fn describe(name: String, kind: Kind, part: bool, size: u64, backing: Backing) -> Entry {
    let meta = if part {
        None
    } else {
        format::peek_meta(&backing, kind).ok().flatten()
    };
    let unfinished = part || (kind == Kind::Torch && meta.is_none());
    Entry {
        name,
        kind,
        size,
        meta,
        unfinished,
    }
}

fn backing(name: &str) -> Option<Backing> {
    if let Some(held) = memory().iter().find(|held| held.name == name) {
        return Some(Backing::Memory(Arc::clone(&held.bytes)));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = dir().join(name);
        if path.is_file() {
            return Some(Backing::File(path));
        }
    }
    None
}

pub(crate) fn play(name: &str) -> Result<(), String> {
    let (kind, part) = kind_of(name).ok_or_else(|| format!("{name} is not a replay"))?;
    let backing = backing(name).ok_or_else(|| format!("{name} is gone"))?;
    super::play::start(backing, kind, part, name.to_owned())
}

pub(crate) fn delete(name: &str) -> Result<(), String> {
    let mut mem = memory();
    if let Some(at) = mem.iter().position(|held| held.name == name) {
        mem.remove(at);
        return Ok(());
    }
    drop(mem);
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::remove_file(dir().join(name)).map_err(|e| e.to_string())
    }
    #[cfg(target_arch = "wasm32")]
    Err(format!("{name} is gone"))
}

pub(crate) fn rename(name: &str, new: &str) -> Result<String, String> {
    let (kind, part) = kind_of(name).ok_or_else(|| format!("{name} is not a replay"))?;
    let stem: String = new
        .trim()
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    if stem.is_empty() {
        return Err("the name is empty".into());
    }
    let mut target = format!("{stem}.{}", kind.extension());
    if part {
        target.push_str(PART);
    }
    if target == name {
        return Ok(target);
    }
    if backing(&target).is_some() {
        return Err(format!("{target} already exists"));
    }
    let mut mem = memory();
    if let Some(held) = mem.iter_mut().find(|held| held.name == name) {
        held.name = target.clone();
        return Ok(target);
    }
    drop(mem);
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::fs::rename(dir().join(name), dir().join(&target)).map_err(|e| e.to_string())?;
        Ok(target)
    }
    #[cfg(target_arch = "wasm32")]
    Err(format!("{name} is gone"))
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn keep(name: &str, bytes: Vec<u8>) {
    #[cfg(target_arch = "wasm32")]
    if let Err(e) = crate::platform::download::save(name, &bytes, "application/octet-stream") {
        crate::log_warn!("replay", "could not offer {name} for download: {e}");
    }
    hold(name.to_owned(), bytes, false);
}

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub(crate) fn add_opened(name: String, bytes: Vec<u8>) -> Result<(), String> {
    if kind_of(&name).is_none() {
        return Err(format!("{name} is not a .mcpr or .torchreplay file"));
    }
    hold(name, bytes, true);
    Ok(())
}
