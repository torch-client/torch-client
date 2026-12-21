#![cfg_attr(not(lua_mods), allow(dead_code))]

//! Named snapshots of the whole module setup, kept together in one file.

use std::sync::{Mutex, PoisonError};

use serde_json::{Value as Json, json};

use super::registry::{MODULES, Mode};
use super::{persist, store};
use crate::platform::storage;

const NAME_MAX: usize = 24;

struct Profile {
    name: String,
    saved: u64,
    on: usize,
    doc: String,
}

struct Book {
    active: Option<String>,
    list: Vec<Profile>,
}

static BOOK: Mutex<Option<Book>> = Mutex::new(None);

pub struct Row {
    pub name: String,
    pub on: usize,
    pub saved: u64,
    pub active: bool,
}

fn with_book<R>(f: impl FnOnce(&mut Book) -> R) -> R {
    let mut guard = BOOK.lock().unwrap_or_else(PoisonError::into_inner);
    f(guard.get_or_insert_with(read))
}

fn read() -> Book {
    let mut book = Book {
        active: None,
        list: Vec::new(),
    };
    let Some(text) = storage::PROFILES.load() else {
        return book;
    };
    let Ok(Json::Object(root)) = serde_json::from_str::<Json>(&text) else {
        return book;
    };
    book.active = root
        .get("active")
        .and_then(Json::as_str)
        .map(str::to_string);
    if let Some(rows) = root.get("profiles").and_then(Json::as_array) {
        for row in rows {
            let (Some(name), Some(doc)) = (
                row.get("name").and_then(Json::as_str),
                row.get("doc").and_then(Json::as_str),
            ) else {
                continue;
            };
            book.list.push(Profile {
                name: name.to_string(),
                saved: row.get("saved").and_then(Json::as_u64).unwrap_or(0),
                on: persist::count_saved(doc),
                doc: doc.to_string(),
            });
        }
    }
    book
}

fn write(book: &Book) {
    let list: Vec<Json> = book
        .list
        .iter()
        .map(|p| json!({ "name": p.name, "saved": p.saved, "doc": p.doc }))
        .collect();
    let text = json!({ "version": 1, "active": book.active, "profiles": list }).to_string();
    storage::PROFILES.store(&text);
}

pub fn now_secs() -> u64 {
    crate::platform::time::unix_time().as_secs()
}

fn taken(book: &Book, name: &str) -> bool {
    book.list.iter().any(|p| p.name == name) || Mode::NAMES.iter().any(|t| *t == name)
}

fn unique(book: &Book, base: &str) -> String {
    if !taken(book, base) {
        return base.to_string();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken(book, n))
        .unwrap_or_default()
}

fn numbered(book: &Book) -> String {
    (1..)
        .map(|i| format!("Profile {i}"))
        .find(|n| !taken(book, n))
        .unwrap_or_default()
}

fn add(book: &mut Book, name: &str, doc: String) -> String {
    let name = unique(book, name);
    book.list.push(Profile {
        name: name.clone(),
        saved: now_secs(),
        on: persist::count_saved(&doc),
        doc,
    });
    write(book);
    name
}

pub fn active() -> Option<String> {
    with_book(|b| {
        b.active
            .clone()
            .filter(|a| b.list.iter().any(|p| &p.name == a))
    })
}

pub fn rows() -> Vec<Row> {
    with_book(|b| {
        b.list
            .iter()
            .map(|p| Row {
                name: p.name.clone(),
                on: p.on,
                saved: p.saved,
                active: b.active.as_deref() == Some(p.name.as_str()),
            })
            .collect()
    })
}

pub fn count_on() -> usize {
    persist::count_on(store())
}

pub fn allowed(mode: Mode) -> usize {
    MODULES.iter().filter(|m| m.mode <= mode).count()
}

pub fn save_current() -> String {
    let doc = persist::snapshot(store());
    with_book(|b| {
        let name = numbered(b);
        let name = add(b, &name, doc);
        b.active = Some(name.clone());
        write(b);
        name
    })
}

pub fn save_tier_copy(mode: Mode) -> String {
    let text = persist::snapshot(store());
    let doc = match serde_json::from_str::<Json>(&text) {
        Ok(mut root) => {
            if let Some(obj) = root.as_object_mut() {
                obj.insert("profile".to_string(), json!(Mode::NAMES[mode as usize]));
            }
            root.to_string()
        }
        Err(_) => text,
    };
    with_book(|b| {
        let base = format!("{} copy", Mode::NAMES[mode as usize]);
        add(b, &base, doc)
    })
}

pub fn load(name: &str) -> bool {
    let Some(doc) = with_book(|b| b.list.iter().find(|p| p.name == name).map(|p| p.doc.clone()))
    else {
        return false;
    };
    let s = store();
    persist::reset_defaults(s);
    let ok = persist::apply(s, &doc);
    if ok {
        with_book(|b| {
            b.active = Some(name.to_string());
            write(b);
        });
    }
    ok
}

pub fn load_tier(mode: Mode) {
    store().set_profile(mode);
    with_book(|b| {
        b.active = None;
        write(b);
    });
}

pub fn delete(name: &str) {
    with_book(|b| {
        b.list.retain(|p| p.name != name);
        if b.active.as_deref() == Some(name) {
            b.active = None;
        }
        write(b);
    });
}

pub fn rename(old: &str, wanted: &str) -> Option<String> {
    let wanted: String = wanted
        .lines()
        .next()
        .unwrap_or("")
        .trim()
        .chars()
        .take(NAME_MAX)
        .collect();
    if wanted.is_empty() || wanted.starts_with('{') {
        return None;
    }
    with_book(|b| {
        let i = b.list.iter().position(|p| p.name == old)?;
        if b.list[i].name == wanted {
            return Some(wanted);
        }
        let name = unique(b, &wanted);
        if b.active.as_deref() == Some(old) {
            b.active = Some(name.clone());
        }
        b.list[i].name = name.clone();
        write(b);
        Some(name)
    })
}

pub fn export_current() -> (String, String) {
    let name = active().unwrap_or_else(|| store().profile().label().to_string());
    let doc = serde_json::from_str::<Json>(&persist::snapshot(store())).unwrap_or(Json::Null);
    let text = json!({ "torch_profile": 1, "name": name, "doc": doc }).to_string();
    (name, text)
}

pub fn import(text: &str) -> Option<String> {
    let root = serde_json::from_str::<Json>(text.trim()).ok()?;
    let wrapped = root.get("torch_profile").is_some();
    let (name, doc) = if wrapped {
        let name = root
            .get("name")
            .and_then(Json::as_str)
            .unwrap_or("Imported")
            .chars()
            .take(NAME_MAX)
            .collect::<String>();
        (name, root.get("doc")?.clone())
    } else {
        ("Imported".to_string(), root)
    };
    doc.get("modules")?.as_object()?;
    let doc = doc.to_string();
    Some(with_book(|b| add(b, &name, doc)))
}
