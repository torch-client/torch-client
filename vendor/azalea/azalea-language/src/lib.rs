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
