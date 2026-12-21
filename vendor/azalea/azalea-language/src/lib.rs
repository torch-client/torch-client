use std::sync::OnceLock;

pub type Lookup = fn(&str) -> Option<String>;

static LOOKUP: OnceLock<Lookup> = OnceLock::new();

pub fn set_lookup(lookup: Lookup) -> bool {
    LOOKUP.set(lookup).is_ok()
}

pub fn get(key: &str) -> Option<String> {
    let lookup = LOOKUP.get()?;
    lookup(key)
}

static KEYBIND_LOOKUP: OnceLock<Lookup> = OnceLock::new();

pub fn set_keybind_lookup(lookup: Lookup) -> bool {
    KEYBIND_LOOKUP.set(lookup).is_ok()
}

pub fn keybind(id: &str) -> Option<String> {
    let lookup = KEYBIND_LOOKUP.get()?;
    lookup(id)
}
