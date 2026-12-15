use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::Arc;

pub(crate) fn dir() -> PathBuf {
    crate::client::assets::root().join("sounds")
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Set {
    #[cfg(not(feature = "small_audio"))]
    Full,
    Small,
}

impl Set {
    #[cfg(not(feature = "small_audio"))]
    const ALL: [Set; 2] = [Set::Full, Set::Small];
    #[cfg(feature = "small_audio")]
    const ALL: [Set; 1] = [Set::Small];

    fn suffix(self) -> &'static str {
        match self {
            #[cfg(not(feature = "small_audio"))]
            Set::Full => "",
            Set::Small => ".small",
        }
    }
}

fn pack_path(index_id: &str, set: Set) -> PathBuf {
    dir().join(format!("{index_id}{}.bin", set.suffix()))
}

fn defs_path(index_id: &str, set: Set) -> PathBuf {
    dir().join(format!("{index_id}{}.json", set.suffix()))
}

pub(crate) fn installed_set(index_id: &str) -> Option<Set> {
    Set::ALL
        .into_iter()
        .find(|&set| pack_path(index_id, set).is_file() && defs_path(index_id, set).is_file())
}

pub(crate) fn installed(index_id: &str) -> bool {
    installed_set(index_id).is_some()
}

pub(crate) fn save(index_id: &str, set: Set, pack: &[u8], defs: &str) -> Result<(), String> {
    let write = |path: PathBuf, bytes: &[u8]| -> Result<(), String> {
        crate::client::assets::write_whole(&path, bytes)?;
        crate::log_debug!("audio", "wrote {} ({} bytes)", path.display(), bytes.len());
        Ok(())
    };
    write(pack_path(index_id, set), pack)?;
    write(defs_path(index_id, set), defs.as_bytes())
}

pub(crate) fn uncaptioned(index_id: &str) -> Option<String> {
    let small = installed_set(index_id).filter(|set| *set == Set::Small)?;
    load_defs(index_id, small).filter(|text| super::subset::uncaptioned(text))
}

pub(crate) fn save_small_defs(index_id: &str, defs: &str) -> Result<(), String> {
    crate::client::assets::write_whole(&defs_path(index_id, Set::Small), defs.as_bytes())
}

pub(crate) fn load_defs(index_id: &str, set: Set) -> Option<String> {
    std::fs::read_to_string(defs_path(index_id, set)).ok()
}

#[derive(Clone, Copy)]
struct Span {
    offset: u64,
    length: u32,
}

pub(crate) struct Pack {
    table: HashMap<String, Span>,
    file: File,
    set: Set,
    cache: HashMap<String, Arc<[u8]>>,
}

const MAX_CACHED: usize = 512;

impl Pack {
    pub(crate) fn open(index_id: &str) -> Result<Pack, String> {
        let set =
            installed_set(index_id).ok_or_else(|| format!("no sound set for index {index_id}"))?;
        let path = pack_path(index_id, set);
        let file = File::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut reader = std::io::BufReader::new(file);

        let (spans, consumed) = crate::platform::assets::read_table(&mut reader)
            .map_err(|e| format!("the sound pack: {e}"))?;

        let mut table = HashMap::with_capacity(spans.len());
        let mut offset = consumed;
        for (key, length) in spans {
            table.insert(key, Span { offset, length });
            offset += length as u64;
        }

        crate::log_debug!(
            "audio",
            "sound pack {index_id} ({set:?}): {} files",
            table.len()
        );
        Ok(Pack {
            table,
            file: reader.into_inner(),
            set,
            cache: HashMap::new(),
        })
    }

    pub(crate) fn read(&mut self, key: &str, stream: bool) -> Option<Arc<[u8]>> {
        if let Some(hit) = self.cache.get(key) {
            return Some(hit.clone());
        }
        let bytes = match super::pack_override(key) {
            Some(bytes) => bytes,
            None => self.from_file(key)?,
        };
        if stream {
            return Some(bytes);
        }
        if self.cache.len() >= MAX_CACHED {
            self.cache.clear();
        }
        self.cache.insert(key.to_owned(), bytes.clone());
        Some(bytes)
    }

    fn from_file(&mut self, key: &str) -> Option<Arc<[u8]>> {
        let span = *self.table.get(key)?;
        self.file.seek(SeekFrom::Start(span.offset)).ok()?;
        let mut buf = vec![0u8; span.length as usize];
        self.file.read_exact(&mut buf).ok()?;
        Some(buf.into())
    }

    #[cfg(resource_packs)]
    pub(crate) fn has(&self, key: &str) -> bool {
        self.table.contains_key(key)
            || crate::platform::assets::archive::pack_has(&super::defs::layer_key(key))
    }

    pub(crate) fn set(&self) -> Set {
        self.set
    }

    pub(crate) fn clear_cache(&mut self) {
        self.cache.clear();
    }

    pub(crate) fn len(&self) -> usize {
        self.table.len()
    }
}
