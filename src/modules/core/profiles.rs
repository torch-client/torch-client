use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::lang::{tr, trf};
use crate::modules::{persist, store};
use crate::platform::storage::{ACTIVE_PROFILE, profile as disk};

pub(crate) use disk::{active, list, read_only};

pub const DEFAULT: &str = "Default";
pub const NAME_MAX: usize = 24;
const UNDO_DEPTH: usize = 20;

struct Step {
    kind: Kind,
    to: String,
    name: Option<String>,
    was: disk::Sections,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Load,
    Overwrite,
    Delete,
}

static UNDO: Mutex<VecDeque<Step>> = Mutex::new(VecDeque::new());

fn undo_steps() -> MutexGuard<'static, VecDeque<Step>> {
    UNDO.lock().unwrap_or_else(PoisonError::into_inner)
}

fn push(step: Step) {
    let mut steps = undo_steps();
    if steps.len() == UNDO_DEPTH {
        steps.pop_front();
    }
    steps.push_back(step);
}

pub fn title(name: Option<&str>) -> &str {
    name.unwrap_or(DEFAULT)
}

pub fn find(typed: &str) -> Option<Option<String>> {
    if disk::same(typed, DEFAULT) {
        return Some(None);
    }
    list().into_iter().find(|n| disk::same(n, typed)).map(Some)
}

pub fn start(asked: Option<&str>) -> Result<(), String> {
    let name = match asked {
        Some(typed) => find(typed.trim()).ok_or_else(|| {
            let names: Vec<String> = std::iter::once(DEFAULT.to_owned()).chain(list()).collect();
            format!(
                "There is no profile `{typed}`. Profiles: {}.",
                names.join(", ")
            )
        })?,
        None => ACTIVE_PROFILE
            .load()
            .and_then(|name| find(name.trim()))
            .flatten(),
    };
    disk::open(name.as_deref());
    let how = if read_only() {
        ", read only: another window has it open"
    } else {
        ""
    };
    crate::log_info!("profile", "{}{how}", title(name.as_deref()));
    Ok(())
}

pub fn warn_read_only(shared: &crate::session::SharedMutex) {
    use crate::gui::toast::{SystemId, ToastEvent};
    if !read_only() {
        return;
    }
    let name = active();
    let plain = |text: &str| crate::text::styled(text, Default::default());
    crate::session::queue_toasts(
        shared,
        [ToastEvent::System {
            id: SystemId::ProfileReadOnly,
            title: plain(&trf!("clickgui.profiles.toast", title(name.as_deref()))),
            message: plain(tr!("clickgui.profiles.read_only")),
            multiline: true,
        }],
    );
}

fn flush() {
    crate::modules::flush_changed();
    crate::gui::clickgui::flush_look();
}

fn now() -> Result<disk::Sections, String> {
    flush();
    #[cfg(lua_mods)]
    if !crate::modules::script::save_state(store()) {
        return Err(busy());
    }
    Ok(disk::capture())
}

fn busy() -> String {
    tr!("clickgui.profiles.err_busy_mod").to_owned()
}

fn switch(
    name: Option<&str>,
    content: Option<disk::Sections>,
) -> Result<(Option<String>, disk::Sections), String> {
    flush();
    let mut left = None;
    let go = || {
        left = Some((active(), disk::capture()));
        disk::open(name);
        if let Some(content) = content
            && let Err(e) = disk::replace(content)
        {
            crate::log_warn!("profile", "could not write {}: {e}", title(name));
        }
        persist::apply(store());
    };
    #[cfg(lua_mods)]
    let switched = crate::modules::script::switch_state(store(), go);
    #[cfg(not(lua_mods))]
    let switched = {
        go();
        true
    };
    let Some(left) = left.filter(|_| switched) else {
        return Err(busy());
    };
    crate::gui::clickgui::look_replaced();
    #[cfg(feature = "hud_editor")]
    crate::gui::hud_layout::reload();
    ACTIVE_PROFILE.store(name.unwrap_or_default());
    Ok(left)
}

pub fn load(name: Option<&str>) -> Result<(), String> {
    let (left, was) = switch(name, None)?;
    push(Step {
        kind: Kind::Load,
        to: title(name).to_owned(),
        name: left,
        was,
    });
    Ok(())
}

pub fn save_as(typed: &str) -> Result<(), String> {
    let name = new_name(typed)?;
    write(Some(name), &now()?)?;
    disk::open(Some(name));
    ACTIVE_PROFILE.store(name);
    crate::modules::commands::profiles_changed();
    Ok(())
}

pub fn overwrite(name: Option<&str>) -> Result<(), String> {
    let now = now()?;
    let was = disk::read(name);
    write(name, &now)?;
    push(Step {
        kind: Kind::Overwrite,
        to: title(name).to_owned(),
        name: name.map(str::to_owned),
        was,
    });
    Ok(())
}

pub fn delete(name: &str) -> Result<(), String> {
    if active().as_deref() == Some(name) {
        return Err(tr!("clickgui.profiles.err_active").to_owned());
    }
    let was = disk::read(Some(name));
    claimed(Some(name), || disk::delete(name))?;
    crate::modules::commands::profiles_changed();
    push(Step {
        kind: Kind::Delete,
        to: name.to_owned(),
        name: Some(name.to_owned()),
        was,
    });
    Ok(())
}

pub fn rename(old: &str, typed: &str) -> Result<(), String> {
    let new = if disk::same(old, typed.trim()) {
        valid(typed)?
    } else {
        new_name(typed)?
    };
    if old == new {
        return Ok(());
    }
    claimed(Some(old), || disk::rename(old, new))?;
    crate::modules::commands::profiles_changed();
    if active().as_deref() == Some(new) {
        ACTIVE_PROFILE.store(new);
    }
    for step in undo_steps().iter_mut() {
        if step.name.as_deref() == Some(old) {
            step.name = Some(new.to_owned());
        }
        if step.to == old {
            step.to = new.to_owned();
        }
    }
    Ok(())
}

pub fn undo_label() -> Option<String> {
    let steps = undo_steps();
    let step = steps.back()?;
    Some(match step.kind {
        Kind::Load => trf!("clickgui.profiles.undo_load", step.to),
        Kind::Overwrite => trf!("clickgui.profiles.undo_overwrite", step.to),
        Kind::Delete => trf!("clickgui.profiles.undo_delete", step.to),
    })
}

pub fn undo() -> Result<(), String> {
    let Some(mut step) = undo_steps().pop_back() else {
        return Ok(());
    };
    if step.kind == Kind::Delete
        && let Some(name) = &step.name
        && find(name).is_some()
    {
        let free = (2..)
            .map(|n| format!("{name} {n}"))
            .find(|n| find(n).is_none());
        step.name = free;
    }
    let name = step.name.as_deref();
    let done = if step.kind == Kind::Load || active().as_deref() == name {
        switch(name, Some(step.was.clone())).map(|_| ())
    } else {
        write(name, &step.was)
    };
    if done.is_err() {
        undo_steps().push_back(step);
    } else if step.kind == Kind::Delete {
        crate::modules::commands::profiles_changed();
    }
    done
}

fn valid(typed: &str) -> Result<&str, String> {
    const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];
    let name = typed.trim();
    if name.is_empty() {
        return Err(tr!("clickgui.profiles.err_empty").to_owned());
    }
    let lower = name.to_lowercase();
    let port = lower
        .strip_prefix("com")
        .or_else(|| lower.strip_prefix("lpt"));
    let device = DEVICES.contains(&lower.as_str())
        || port.is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    let plain = |c: char| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-');
    if device || name.chars().count() > NAME_MAX || !name.chars().all(plain) {
        return Err(trf!("clickgui.profiles.err_name", NAME_MAX));
    }
    Ok(name)
}

fn new_name(typed: &str) -> Result<&str, String> {
    let name = valid(typed)?;
    match find(name) {
        Some(taken) => Err(trf!("clickgui.profiles.err_taken", title(taken.as_deref()))),
        None => Ok(name),
    }
}

fn write(name: Option<&str>, sections: &disk::Sections) -> Result<(), String> {
    claimed(name, || disk::write(name, sections))
}

fn claimed(name: Option<&str>, f: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
    match disk::exclusively(name, f) {
        None => Err(trf!("clickgui.profiles.err_open", title(name))),
        Some(done) => done.map_err(|e| trf!("clickgui.profiles.err_write", e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_safe_file_names() {
        for good in ["pvp", " Crystal PvP ", "farm_2", "a-b", "comb"] {
            assert_eq!(valid(good), Ok(good.trim()));
        }
        for bad in [
            "",
            "  ",
            "../up",
            "a/b",
            "a.b",
            ".locks",
            "con",
            "COM1",
            "abcdefghijklmnopqrstuvwxyz",
        ] {
            assert!(valid(bad).is_err(), "{bad}");
        }
    }
}
