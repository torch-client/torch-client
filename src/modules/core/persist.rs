use std::collections::HashSet;
use std::sync::{Mutex, PoisonError};

use serde_json::{Map, Value as Json, json};

use crate::gui::keybinds::Bound;
use crate::modules::list::{self, BitList};
use crate::modules::registry::{Kind, MODULES, Mode, ModuleDef, ModuleIx};
use crate::modules::{Store, Value};
use crate::platform::storage;

pub fn load(s: &Store) {
    let Some(text) = storage::MODULES.load() else {
        return;
    };
    let Ok(Json::Object(root)) = serde_json::from_str::<Json>(&text) else {
        return;
    };

    if let Some(mode) = saved_mode(&root) {
        s.set_profile(mode);
    }

    let legacy = is_legacy(&root);
    for m in &MODULES {
        if let Some(saved) = saved_module(&root, m.name) {
            let skip = if legacy { moved(m.name) } else { &[] };
            load_module(s, m.id, saved, by_name(m), skip);
        }
    }

    for l in list::ALL {
        load_list(l, &root);
    }
    load_favorites(s, &root);
}

pub(in crate::modules) fn apply(s: &Store) {
    let root = match storage::MODULES
        .load()
        .map(|text| serde_json::from_str(&text))
    {
        Some(Ok(Json::Object(root))) => root,
        _ => Map::new(),
    };
    let mode = saved_mode(&root).unwrap_or(Mode::Blatant);
    if mode < s.profile() {
        s.set_profile(mode);
    }
    let legacy = !root.is_empty() && is_legacy(&root);
    let empty = Map::new();
    for m in &MODULES {
        let saved = saved_module(&root, m.name).unwrap_or(&empty);
        apply_module(
            s,
            m.id,
            saved,
            by_name(m),
            if legacy { moved(m.name) } else { &[] },
        );
    }
    for l in list::ALL {
        if l.touched() {
            l.apply_preset(list::Preset::Defaults);
        }
        load_list(l, &root);
    }
    s.set_favorite_names(Vec::new());
    load_favorites(s, &root);
    s.set_profile(mode);
    *LAST_WRITTEN.lock().unwrap_or_else(PoisonError::into_inner) = None;
}

fn saved_mode(root: &Map<String, Json>) -> Option<Mode> {
    let name = root.get("profile").and_then(Json::as_str)?;
    Mode::NAMES
        .iter()
        .position(|n| *n == name)
        .map(|i| Mode::ALL[i])
}

fn is_legacy(root: &Map<String, Json>) -> bool {
    root.get("version")
        .and_then(Json::as_u64)
        .is_none_or(|v| v < VERSION)
}

fn saved_module<'a>(root: &'a Map<String, Json>, name: &str) -> Option<&'a Map<String, Json>> {
    let mods = root.get("modules")?.as_object()?;
    mods.get(name)
        .or_else(|| old_name(name).and_then(|o| mods.get(o)))?
        .as_object()
}

fn load_favorites(s: &Store, root: &Map<String, Json>) {
    if let Some(f) = root.get("favorites").and_then(Json::as_array) {
        let name = |n: &str| {
            RENAMED
                .iter()
                .find(|(_, old)| *old == n)
                .map_or(n, |(new, _)| *new)
                .to_string()
        };
        s.set_favorite_names(f.iter().filter_map(Json::as_str).map(name).collect());
    }
}

const RENAMED: &[(&str, &str)] = &[("Esp", "PlayerEsp")];

fn old_name(name: &str) -> Option<&'static str> {
    RENAMED
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, old)| *old)
}

const VERSION: u64 = 2;

const MOVED: &[(&str, &[(&str, Value)])] = &[
    (
        "AimAssist",
        &[
            ("Range", Value::Num(4.5)),
            ("FOV", Value::Num(45.0)),
            ("Strength", Value::Num(100.0)),
            ("Friction", Value::Num(40.0)),
            ("Reaction", Value::Range(100.0, 220.0)),
        ],
    ),
    (
        "AutoAnchor",
        &[
            ("Place delay", Value::Range(200.0, 300.0)),
            ("Charge delay", Value::Range(50.0, 100.0)),
            ("Detonate delay", Value::Range(50.0, 100.0)),
        ],
    ),
];

fn moved(name: &str) -> &'static [(&'static str, Value)] {
    MOVED
        .iter()
        .find(|(m, _)| *m == name)
        .map_or(&[], |(_, rows)| *rows)
}

fn is_old_default(v: &Json, old: Value) -> bool {
    let near = |a: f64, b: f32| (a as f32 - b).abs() < 1e-4;
    match old {
        Value::Num(x) => v.as_f64().is_some_and(|a| near(a, x)),
        Value::Range(lo, hi) => v.as_array().is_some_and(|a| {
            matches!(a.as_slice(), [a0, a1]
                if a0.as_f64().is_some_and(|a| near(a, lo)) && a1.as_f64().is_some_and(|a| near(a, hi)))
        }),
        Value::Bool(b) => v.as_bool() == Some(b),
        Value::Choice(_) | Value::Key(_) => false,
    }
}

fn was_default(moved: &[(&str, Value)], key: &str, v: &Json) -> bool {
    moved
        .iter()
        .any(|(k, old)| *k == key && is_old_default(v, *old))
}

fn restores_switch(id: ModuleIx) -> bool {
    #[cfg(feature = "world_download")]
    return id != ModuleIx::from(crate::modules::registry::Id::WorldDownload);
    #[cfg(not(feature = "world_download"))]
    {
        let _ = id;
        true
    }
}

fn by_name(m: &ModuleDef) -> impl Iterator<Item = (usize, &'static str, Kind)> {
    m.slots()
        .zip(m.settings())
        .map(|(slot, def)| (slot, def.name, def.kind))
}

pub(in crate::modules) fn load_module<'a>(
    s: &Store,
    id: ModuleIx,
    saved: &Map<String, Json>,
    settings: impl Iterator<Item = (usize, &'a str, Kind)>,
    moved: &[(&str, Value)],
) {
    if let Some(on) = saved.get("on").and_then(Json::as_bool)
        && restores_switch(id)
    {
        s.set_enabled(id, on);
    }
    if let Some(key) = saved.get("bind").and_then(Json::as_str) {
        s.set_bind(id, Bound::from_serialized_name(key));
    }
    let Some(vals) = saved.get("settings").and_then(Json::as_object) else {
        return;
    };
    for (slot, key, kind) in settings {
        if let Some(v) = vals.get(key) {
            if was_default(moved, key, v) {
                continue;
            }
            read_setting(s, slot, kind, v);
        }
    }
}

pub(in crate::modules) fn apply_module<'a>(
    s: &Store,
    id: ModuleIx,
    saved: &Map<String, Json>,
    settings: impl Iterator<Item = (usize, &'a str, Kind)>,
    moved: &[(&str, Value)],
) {
    let on = saved
        .get("on")
        .and_then(Json::as_bool)
        .unwrap_or_else(|| crate::modules::store::on_by_default(id));
    if !on && restores_switch(id) {
        s.set_enabled(id, false);
    }
    let bind = saved.get("bind").and_then(Json::as_str);
    s.set_bind(id, bind.map_or(Bound::Unbound, Bound::from_serialized_name));
    let vals = saved.get("settings").and_then(Json::as_object);
    for (slot, key, kind) in settings {
        match vals.and_then(|v| v.get(key)) {
            Some(v) if !was_default(moved, key, v) => read_setting(s, slot, kind, v),
            _ => reset_setting(s, slot, kind),
        }
    }
    if on && restores_switch(id) {
        s.set_enabled(id, true);
    }
}

fn reset_setting(s: &Store, slot: usize, kind: Kind) {
    match kind {
        Kind::Text { default, .. } => s.set_text_at(slot, default),
        Kind::List { list } if list.inline => list.apply_preset(list::Preset::Defaults),
        _ => {
            if let Some(v) = Value::default_of(kind) {
                s.set_value(slot, v);
            }
        }
    }
}

pub(in crate::modules) fn module_json<'a>(
    s: &Store,
    id: ModuleIx,
    settings: impl Iterator<Item = (usize, &'a str, Kind)>,
) -> Json {
    let mut vals = Map::new();
    for (slot, key, kind) in settings {
        if let Some(v) = write_setting(s, slot, kind) {
            vals.insert(key.to_string(), v);
        }
    }
    json!({
        "on": s.armed(id),
        "bind": s.bind(id).serialized_name(),
        "settings": vals,
    })
}

fn read_setting(s: &Store, idx: usize, kind: Kind, v: &Json) {
    match kind {
        Kind::Toggle { .. } => {
            if let Some(b) = v.as_bool() {
                s.set_value(idx, Value::Bool(b));
            }
        }
        Kind::Slider { min, max, .. } => {
            if let Some(x) = v.as_f64() {
                let max = crate::modules::registry::typed_max(idx, max);
                s.set_value(idx, Value::Num((x as f32).clamp(min, max)));
            }
        }
        Kind::Range { min, max, .. } => {
            if let Some(a) = v.as_array()
                && let [lo, hi] = a.as_slice()
                && let (Some(lo), Some(hi)) = (lo.as_f64(), hi.as_f64())
            {
                let (lo, hi) = ((lo as f32).clamp(min, max), (hi as f32).clamp(min, max));
                s.set_value(idx, Value::Range(lo.min(hi), lo.max(hi)));
            }
        }
        Kind::Enum { options, .. } => {
            if let Some(name) = v.as_str()
                && let Some(c) = options.iter().position(|o| *o == name)
            {
                s.set_value(idx, Value::Choice(c as u8));
            }
        }
        Kind::Text { max_len, .. } => {
            if let Some(t) = v.as_str() {
                s.set_text_at(idx, &t.chars().take(max_len).collect::<String>());
            }
        }
        Kind::Key { .. } => {
            if let Some(name) = v.as_str() {
                s.set_value(idx, Value::Key(Bound::from_serialized_name(name)));
            }
        }
        #[cfg(lua_mods)]
        Kind::List { list } if list.inline => {
            if let Some(a) = v.as_array() {
                let on: std::collections::HashSet<&str> =
                    a.iter().filter_map(Json::as_str).collect();
                list.set_only(|label| on.contains(label));
            }
        }
        Kind::List { .. } => {}
        Kind::Button { .. } => {}
    }
}

static LAST_WRITTEN: Mutex<Option<String>> = Mutex::new(None);

pub fn flush_changed(s: &Store) {
    let text = document(s);
    let mut last = LAST_WRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
    let known = last.get_or_insert_with(|| storage::MODULES.load().unwrap_or_default());
    if *known != text {
        storage::MODULES.store(&text);
        *known = text;
    }
}

fn document(s: &Store) -> String {
    let mut mods = Map::new();
    for m in &MODULES {
        mods.insert(m.name.to_string(), module_json(s, m.id, by_name(m)));
    }

    let mut root = Map::new();
    root.insert("version".to_string(), json!(VERSION));
    root.insert(
        "profile".to_string(),
        json!(Mode::NAMES[s.profile() as usize]),
    );
    root.insert("modules".to_string(), Json::Object(mods));
    let favorites = s.favorite_names();
    if !favorites.is_empty() {
        root.insert("favorites".to_string(), json!(favorites));
    }
    for l in list::ALL {
        if let Some(rows) = save_list(l) {
            root.insert(l.key.to_string(), rows);
        }
    }
    Json::Object(root).to_string()
}

fn write_setting(s: &Store, slot: usize, kind: Kind) -> Option<Json> {
    let value = s.value(slot);
    if value.is_some() && value == Value::default_of(kind) {
        return None;
    }
    Some(match (kind, value) {
        (Kind::Text { default, .. }, _) => {
            let text = s.text_at(slot);
            if text == default {
                return None;
            }
            json!(text)
        }
        (_, Some(Value::Bool(b))) => json!(b),
        (_, Some(Value::Num(x))) => json!(x),
        (_, Some(Value::Range(lo, hi))) => json!([lo, hi]),
        (Kind::Enum { options, .. }, Some(Value::Choice(c))) => json!(options.get(c as usize)?),
        (_, Some(Value::Key(b))) => json!(b.serialized_name()),
        (Kind::List { list }, _) if list.inline => {
            if (0..list.count()).all(|i| list.enabled(i) == list.default_on(i)) {
                return None;
            }
            json!(
                (0..list.count())
                    .filter(|&i| list.enabled(i))
                    .map(|i| list.label(i))
                    .collect::<Vec<_>>()
            )
        }
        _ => return None,
    })
}

fn save_list(l: &BitList) -> Option<Json> {
    if !l.touched() {
        return None;
    }
    if l.colored {
        let mut rows = Map::new();
        for i in 0..l.count() {
            if !l.is_default(i) {
                rows.insert(
                    l.label(i).to_string(),
                    json!({ "on": l.enabled(i), "color": l.color(i) }),
                );
            }
        }
        (!rows.is_empty()).then_some(Json::Object(rows))
    } else {
        let rows: Vec<Json> = (0..l.count())
            .filter(|&i| l.enabled(i) != l.default_on(i))
            .map(|i| json!(l.label(i)))
            .collect();
        (!rows.is_empty()).then_some(Json::Array(rows))
    }
}

fn load_list(l: &BitList, root: &Map<String, Json>) {
    let Some(saved) = root.get(l.key) else {
        return;
    };
    if l.colored {
        let Some(saved) = saved.as_object() else {
            return;
        };
        for i in 0..l.count() {
            let Some(row) = saved.get(l.label(i)).and_then(Json::as_object) else {
                continue;
            };
            if let Some(on) = row.get("on").and_then(Json::as_bool) {
                l.set_enabled(i, on);
            }
            if let Some(c) = row.get("color").and_then(Json::as_u64) {
                l.set_color(i, c as u32);
            }
        }
    } else {
        let Some(saved) = saved.as_array() else {
            return;
        };
        let saved: HashSet<&str> = saved.iter().filter_map(Json::as_str).collect();
        for i in 0..l.count() {
            if saved.contains(l.label(i)) {
                l.set_enabled(i, !l.default_on(i));
            }
        }
    }
}
