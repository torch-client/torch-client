use std::collections::BTreeMap;
use std::io::Cursor;
use std::str::FromStr;

use azalea_buf::AzBuf;
use azalea_core::registry_holder::RegistryHolder;
use azalea_inventory::ItemStack;
use azalea_protocol::packets::PROTOCOL_VERSION;
use azalea_registry::builtin::ItemKind;
use base64::Engine as _;
use parking_lot::Mutex;
use serde_json::{Value, json};

use crate::play::registry_ids;

pub(crate) const ROWS: usize = 9;
pub(crate) const SLOTS: usize = 9;

#[derive(Clone)]
struct Entry {
    id: String,
    count: i32,
    protocol: i64,
    data: Vec<u8>,
}

#[derive(Clone, Default)]
struct Document {
    names: BTreeMap<String, Vec<String>>,
    rows: [[Option<Entry>; SLOTS]; ROWS],
}

static DOCUMENT: Mutex<Option<Document>> = Mutex::new(None);

fn with_document<R>(f: impl FnOnce(&mut Document) -> R) -> R {
    let mut guard = DOCUMENT.lock();
    f(guard.get_or_insert_with(read))
}

fn read() -> Document {
    let Some(text) = crate::platform::storage::HOTBARS.load() else {
        return Document::default();
    };
    let Ok(root) = serde_json::from_str::<Value>(&text) else {
        bevy::log::warn!("hotbar.json is not JSON; starting with empty saved hotbars");
        return Document::default();
    };
    let file_protocol = root.get("protocol").and_then(Value::as_i64).unwrap_or(0);
    let mut doc = Document::default();
    if let Some(names) = root.get("names").and_then(Value::as_object) {
        for (registry, list) in names {
            let list = list
                .as_array()
                .map(|l| {
                    l.iter()
                        .map(|n| n.as_str().unwrap_or_default().to_owned())
                        .collect()
                })
                .unwrap_or_default();
            doc.names.insert(registry.clone(), list);
        }
    }
    let rows = root.get("hotbars").and_then(Value::as_array);
    for (r, row) in rows.into_iter().flatten().take(ROWS).enumerate() {
        let Some(row) = row.as_array().filter(|row| row.len() == SLOTS) else {
            continue;
        };
        for (s, cell) in row.iter().enumerate() {
            doc.rows[r][s] = entry_from(cell, file_protocol);
        }
    }
    doc
}

fn entry_from(cell: &Value, file_protocol: i64) -> Option<Entry> {
    let id = cell.get("id")?.as_str()?.to_owned();
    let count = cell.get("count").and_then(Value::as_i64).unwrap_or(1) as i32;
    let protocol = cell
        .get("protocol")
        .and_then(Value::as_i64)
        .unwrap_or(file_protocol);
    let data = cell
        .get("data")
        .and_then(Value::as_str)
        .and_then(|b| base64::engine::general_purpose::STANDARD.decode(b).ok())
        .unwrap_or_default();
    Some(Entry {
        id,
        count,
        protocol,
        data,
    })
}

fn write(doc: &Document) {
    let rows: Vec<Value> = doc
        .rows
        .iter()
        .map(|row| {
            Value::Array(
                row.iter()
                    .map(|cell| match cell {
                        None => Value::Null,
                        Some(e) => json!({
                            "id": e.id,
                            "count": e.count,
                            "protocol": e.protocol,
                            "data": base64::engine::general_purpose::STANDARD.encode(&e.data),
                        }),
                    })
                    .collect(),
            )
        })
        .collect();
    let root = json!({
        "protocol": PROTOCOL_VERSION,
        "names": doc.names,
        "hotbars": rows,
    });
    crate::platform::storage::HOTBARS.store(&root.to_string());
}

pub(crate) fn save(row: usize, stacks: &[ItemStack], registries: &RegistryHolder) {
    with_document(|doc| {
        let mut saved: [Option<Entry>; SLOTS] = Default::default();
        for (slot, stack) in stacks.iter().take(SLOTS).enumerate() {
            let ItemStack::Present(data) = stack else {
                continue;
            };
            let id = data
                .kind
                .to_str()
                .trim_start_matches("minecraft:")
                .to_owned();
            let count = data.count;
            let mut stack = stack.clone();
            let names = &mut doc.names;
            registry_ids::walk(&mut stack, &mut |registry, server_id| {
                let name = registry_ids::name_of(registries, registry, server_id)?;
                let list = names.entry(registry.to_owned()).or_default();
                let at = list.iter().position(|n| *n == name).unwrap_or_else(|| {
                    list.push(name);
                    list.len() - 1
                });
                Some(at as u32)
            });
            let mut bytes = Vec::new();
            if stack.azalea_write(&mut bytes).is_err() {
                bytes.clear();
            }
            saved[slot] = Some(Entry {
                id,
                count,
                protocol: i64::from(PROTOCOL_VERSION),
                data: bytes,
            });
        }
        doc.rows[row.min(ROWS - 1)] = saved;
        write(doc);
    });
}

pub(crate) fn load(row: usize, registries: &RegistryHolder) -> [ItemStack; SLOTS] {
    with_document(|doc| {
        let row = &doc.rows[row.min(ROWS - 1)];
        std::array::from_fn(|slot| {
            row[slot]
                .as_ref()
                .map_or(ItemStack::Empty, |e| stack_of(e, &doc.names, registries))
        })
    })
}

pub(crate) fn all(registries: &RegistryHolder) -> [Option<[ItemStack; SLOTS]>; ROWS] {
    with_document(|doc| {
        std::array::from_fn(|r| {
            let row = &doc.rows[r];
            row.iter().any(Option::is_some).then(|| {
                std::array::from_fn(|s| {
                    row[s]
                        .as_ref()
                        .map_or(ItemStack::Empty, |e| stack_of(e, &doc.names, registries))
                })
            })
        })
    })
}

pub(crate) type Published = [Option<[crate::session::SlotStack; SLOTS]>; ROWS];

pub(crate) fn publish(
    registries: &RegistryHolder,
    advanced_tooltips: bool,
) -> std::sync::Arc<Published> {
    let rows = all(registries);
    std::sync::Arc::new(rows.map(|row| {
        row.map(|row| {
            row.map(|stack| {
                crate::play::inventory_bridge::slot_stack(
                    &stack,
                    Some(registries),
                    advanced_tooltips,
                )
            })
        })
    }))
}

fn stack_of(
    entry: &Entry,
    names: &BTreeMap<String, Vec<String>>,
    registries: &RegistryHolder,
) -> ItemStack {
    if !entry.data.is_empty()
        && entry.protocol == i64::from(PROTOCOL_VERSION)
        && let Ok(mut stack) = ItemStack::read_strict(&mut Cursor::new(&entry.data[..]))
    {
        registry_ids::walk(&mut stack, &mut |registry, at| {
            let name = names.get(registry)?.get(at as usize)?;
            registry_ids::id_of(registries, registry, name)
        });
        return stack;
    }
    ItemKind::from_str(&entry.id).map_or(ItemStack::Empty, |kind| ItemStack::new(kind, entry.count))
}
