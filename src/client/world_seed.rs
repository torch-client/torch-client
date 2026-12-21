use crate::platform::storage::WORLD_SEEDS;
use crate::session::SharedMutex;

#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Key {
    pub hash: i64,
    pub server: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    World,
    Typed,
    #[cfg(feature = "click_gui")]
    Found,
}

type Entry = (i64, String, String);

pub fn key(shared: &SharedMutex) -> Key {
    Key {
        hash: crate::modules::seed_xray::server_hash(),
        server: shared
            .lock()
            .unwrap()
            .session
            .server_key()
            .unwrap_or_default(),
    }
}

fn load() -> Vec<Entry> {
    WORLD_SEEDS
        .load()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn position(entries: &[Entry], key: &Key) -> Option<usize> {
    if key.hash != 0 {
        entries.iter().position(|e| e.0 == key.hash)
    } else {
        entries
            .iter()
            .position(|e| !key.server.is_empty() && e.0 == 0 && e.1 == key.server)
    }
}

pub fn typed(key: &Key) -> String {
    let mut entries = load();
    position(&entries, key)
        .map(|i| entries.swap_remove(i).2)
        .unwrap_or_default()
}

pub fn remember(key: &Key, text: &str) {
    let mut entries = load();
    if let Some(i) = position(&entries, key) {
        entries.remove(i);
    }
    let text = text.trim();
    if !text.is_empty() {
        entries.push((key.hash, key.server.clone(), text.to_owned()));
    }
    WORLD_SEEDS.store(&serde_json::to_string(&entries).unwrap_or_default());
}

pub fn resolve(key: &Key, typed: &str) -> Option<(i64, Source)> {
    if let Some(seed) = crate::singleplayer::backend::local_seed() {
        return Some((seed, Source::World));
    }
    if let Some(seed) = crate::modules::seed_xray::parse_seed(typed) {
        return Some((seed, Source::Typed));
    }
    #[cfg(feature = "click_gui")]
    if let Some((seed, _)) = crate::modules::locate::seed()
        && matches(key, seed) != Some(false)
    {
        return Some((seed, Source::Found));
    }
    #[cfg(not(feature = "click_gui"))]
    let _ = key;
    None
}

pub fn matches(key: &Key, seed: i64) -> Option<bool> {
    (key.hash != 0).then(|| crate::util::hash::obfuscate_seed(seed) == key.hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_decides_and_the_address_stands_in_for_a_hidden_one() {
        let entries: Vec<Entry> = vec![
            (7, "a.example".into(), "1".into()),
            (0, "a.example".into(), "2".into()),
        ];
        let at = |hash, server: &str| {
            position(
                &entries,
                &Key {
                    hash,
                    server: server.into(),
                },
            )
        };
        assert_eq!(at(7, "b.example"), Some(0));
        assert_eq!(at(0, "a.example"), Some(1));
        assert_eq!(at(8, "a.example"), None);
        assert_eq!(at(0, ""), None);
    }
}
