use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::gui::toast::{SystemId, ToastEvent};
use crate::platform::upload::{self, Taker};
use crate::singleplayer::store;
use crate::text::Style;

static EXPORTING: AtomicBool = AtomicBool::new(false);
static IMPORTING: AtomicBool = AtomicBool::new(false);
static IMPORTED: AtomicBool = AtomicBool::new(false);

pub(super) fn exporting() -> bool {
    EXPORTING.load(Ordering::Relaxed)
}

pub(super) fn importing() -> bool {
    IMPORTING.load(Ordering::Relaxed)
}

pub(super) fn take_imported() -> bool {
    IMPORTED.swap(false, Ordering::Relaxed)
}

pub(super) fn export(folder: &str) {
    if EXPORTING.swap(true, Ordering::Relaxed) {
        return;
    }
    let folder = folder.to_string();
    let spawned = std::thread::Builder::new()
        .name("world-export".into())
        .spawn(move || {
            let name = format!("{folder}.zip");
            let saved = crate::platform::download::save_with(&name, "application/zip", |out| {
                store::export(&folder, out).map(|_| ())
            });
            let done = match saved {
                Ok(place) => {
                    crate::log_info!("worlds", "exported {folder} to {place}");
                    toast(
                        SystemId::WorldBackup,
                        crate::lang::tr!("singleplayer.export.done"),
                        &place,
                    )
                }
                Err(e) => {
                    crate::log_warn!("worlds", "could not export {folder}: {e}");
                    toast(
                        SystemId::WorldAccessFailure,
                        crate::lang::tr!("singleplayer.export.failed"),
                        &e,
                    )
                }
            };
            raise(done);
            EXPORTING.store(false, Ordering::Relaxed);
        });
    if let Err(e) = spawned {
        crate::log_error!("worlds", "could not start the export: {e}");
        EXPORTING.store(false, Ordering::Relaxed);
    }
}

pub(super) fn choose_import() {
    upload::accept(Taker::World, true);
    upload::choose(Taker::World);
}

pub(super) fn poll_import() {
    upload::accept(Taker::World, true);
    let picked = upload::take(Taker::World);
    if picked.is_empty() {
        return;
    }
    IMPORTING.store(true, Ordering::Relaxed);
    let spawned = std::thread::Builder::new()
        .name("world-import".into())
        .spawn(move || import_all(picked));
    if let Err(e) = spawned {
        crate::log_error!("worlds", "could not start the import: {e}");
        IMPORTING.store(false, Ordering::Relaxed);
    }
}

fn import_all(picked: Vec<PathBuf>) {
    for path in picked {
        let file = path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let done = match store::import(&path) {
            Ok(world) => {
                crate::log_info!("worlds", "imported {file} as {}", world.folder);
                IMPORTED.store(true, Ordering::Relaxed);
                toast(
                    SystemId::WorldBackup,
                    crate::lang::tr!("singleplayer.import.done"),
                    &world.settings.name,
                )
            }
            Err(e) => {
                crate::log_warn!("worlds", "could not import {file}: {e}");
                toast(
                    SystemId::WorldAccessFailure,
                    &crate::lang::trf!("singleplayer.import.failed", file),
                    &e,
                )
            }
        };
        raise(done);
        upload::discard(std::slice::from_ref(&path));
    }
    IMPORTING.store(false, Ordering::Relaxed);
}

fn raise(toast: ToastEvent) {
    if let Some(shared) = crate::SHARED.get() {
        crate::session::queue_toasts(shared, [toast]);
    }
}

fn toast(id: SystemId, title: &str, message: &str) -> ToastEvent {
    ToastEvent::System {
        id,
        title: crate::text::styled(title, Style::default()),
        message: crate::text::styled(message, Style::default()),
        multiline: true,
    }
}
