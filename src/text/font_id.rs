use std::collections::BTreeSet;

use parking_lot::RwLock;

pub const DEFAULT: u8 = 0;

pub const DEFAULT_ID: &str = "minecraft:default";

pub const ALT: u8 = 1;

const ALT_ID: &str = "minecraft:alt";

const FIRST: u8 = ALT + 1;

pub const UNKNOWN: u8 = u8::MAX;

const MOST: usize = (UNKNOWN - FIRST) as usize;

struct Ids {
    names: Vec<String>,
    loaded: BTreeSet<String>,
}

impl Ids {
    const fn new() -> Ids {
        Ids {
            names: Vec::new(),
            loaded: BTreeSet::new(),
        }
    }

    fn find(&self, id: &str) -> Option<u8> {
        self.names
            .iter()
            .position(|name| name == id)
            .map(|i| i as u8 + FIRST)
    }

    fn add(&mut self, id: String) -> u8 {
        if let Some(known) = self.find(&id) {
            return known;
        }
        let most = if self.loaded.contains(&id) {
            MOST
        } else {
            MOST / 2
        };
        if self.names.len() >= most {
            crate::log_warn_once!(
                "font",
                "too many font ids, text in a new one draws as boxes"
            );
            return UNKNOWN;
        }
        self.names.push(id);
        self.names.len() as u8 - 1 + FIRST
    }
}

static IDS: RwLock<Ids> = RwLock::new(Ids::new());

pub fn intern(id: &str) -> Option<u8> {
    let id = crate::util::identifier::parse(id)?;
    if id == DEFAULT_ID {
        return Some(DEFAULT);
    }
    if id == ALT_ID {
        return Some(ALT);
    }
    let known = IDS.read().find(&id);
    Some(known.unwrap_or_else(|| IDS.write().add(id)))
}

pub(super) fn with_name<T>(font: u8, read: impl FnOnce(&str) -> T) -> Option<T> {
    if font == ALT {
        return Some(read(ALT_ID));
    }
    let ids = IDS.read();
    ids.names
        .get(usize::from(font.checked_sub(FIRST)?))
        .map(|name| read(name))
}

pub(super) fn set_loaded(ids: impl Iterator<Item = String>) {
    let loaded = ids.collect();
    IDS.write().loaded = loaded;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_keeps_its_number() {
        assert_eq!(intern("default"), Some(DEFAULT));
        assert_eq!(intern("minecraft:default"), Some(DEFAULT));
        assert_eq!(intern("alt"), Some(ALT));
        assert_eq!(
            with_name(ALT, str::to_owned).as_deref(),
            Some("minecraft:alt")
        );
        assert_eq!(intern("Not An Id"), None);
        let effects = intern("font_id_test:effects").unwrap();
        assert_ne!(effects, DEFAULT);
        assert_eq!(intern("font_id_test:effects"), Some(effects));
        assert_eq!(
            with_name(effects, str::to_owned).as_deref(),
            Some("font_id_test:effects")
        );
        assert_eq!(with_name(DEFAULT, str::len), None);
        assert_eq!(with_name(UNKNOWN, str::len), None);
    }

    #[test]
    fn the_table_is_bounded() {
        let mut ids = Ids::new();
        ids.loaded = (0..300).map(|i| format!("pack:{i}")).collect();
        for i in 0..1000 {
            ids.add(format!("junk:{i}"));
        }
        assert_eq!(ids.names.len(), MOST / 2);
        assert_eq!(ids.add("junk:0".to_owned()), FIRST);
        assert_eq!(ids.add("junk:999".to_owned()), UNKNOWN);
        let numbers: Vec<u8> = (0..300).map(|i| ids.add(format!("pack:{i}"))).collect();
        assert_eq!(ids.names.len(), MOST);
        assert_eq!(numbers[0] as usize, MOST / 2 + FIRST as usize);
        assert_eq!(numbers[MOST - MOST / 2 - 1], UNKNOWN - 1);
        assert_eq!(numbers[299], UNKNOWN);
    }
}
