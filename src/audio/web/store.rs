use std::borrow::Cow;
use std::collections::HashMap;

use crate::audio::subset::Set;
use crate::platform::assets::archive;

pub(crate) const DEFS_KEY: &str = ".sounds.json";

pub(crate) const PREFIX: &str = ".sounds/";

pub(crate) fn archive_key(object_key: &str) -> String {
    format!("{PREFIX}{object_key}")
}

pub(crate) struct Sounds {
    pub(crate) defs: String,
    files: Files,
}

enum Files {
    Resident(HashMap<String, &'static [u8]>),
    Stored(HashMap<String, String>),
}

pub(crate) enum Source<'a> {
    Bytes(Cow<'static, [u8]>),
    Stored(&'a str),
}

impl Sounds {
    pub(crate) fn from_archive() -> Option<Sounds> {
        let defs = std::str::from_utf8(archive::get(DEFS_KEY)?)
            .ok()?
            .to_owned();
        let files = archive::descendants(PREFIX)
            .filter_map(|key| Some((key.to_owned(), archive::get(&archive_key(key))?)))
            .collect();
        Some(Sounds {
            defs,
            files: Files::Resident(files),
        })
    }

    pub(crate) fn stored(defs: String, files: HashMap<String, String>) -> Sounds {
        Sounds {
            defs,
            files: Files::Stored(files),
        }
    }

    pub(crate) fn set(&self) -> Set {
        match self.files {
            Files::Resident(_) => Set::Small,
            Files::Stored(_) => Set::Full,
        }
    }

    pub(crate) fn from_entries(entries: Vec<(String, Vec<u8>)>) -> Option<Sounds> {
        let mut defs = None;
        let mut files = HashMap::with_capacity(entries.len());
        for (key, bytes) in entries {
            if key == DEFS_KEY {
                defs = String::from_utf8(bytes).ok();
            } else if let Some(object_key) = key.strip_prefix(PREFIX) {
                files.insert(object_key.to_owned(), &*Box::leak(bytes.into_boxed_slice()));
            }
        }
        Some(Sounds {
            defs: defs?,
            files: Files::Resident(files),
        })
    }

    pub(crate) fn read(&self, key: &str) -> Option<Source<'_>> {
        if let Some(bytes) = super::super::pack_override(key) {
            return Some(Source::Bytes(Cow::Owned(bytes.to_vec())));
        }
        match &self.files {
            Files::Resident(files) => files
                .get(key)
                .map(|bytes| Source::Bytes(Cow::Borrowed(*bytes))),
            Files::Stored(files) => files.get(key).map(|hash| Source::Stored(hash)),
        }
    }

    #[cfg(resource_packs)]
    pub(crate) fn has(&self, key: &str) -> bool {
        let held = match &self.files {
            Files::Resident(files) => files.contains_key(key),
            Files::Stored(files) => files.contains_key(key),
        };
        held || archive::pack_has(&super::super::defs::layer_key(key))
    }

    pub(crate) fn len(&self) -> usize {
        match &self.files {
            Files::Resident(files) => files.len(),
            Files::Stored(files) => files.len(),
        }
    }
}
