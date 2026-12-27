#[cfg(feature = "click_gui")]
mod args;
#[cfg(feature = "click_gui")]
mod builtin;
#[cfg(feature = "click_gui")]
mod table;
#[cfg(all(test, feature = "click_gui"))]
mod tests;
#[cfg(feature = "click_gui")]
mod tree;

#[cfg(lua_mods)]
pub use args::{Arg, ArgKind, ArgValue, bind, usage};
#[cfg(lua_mods)]
pub use builtin::norm;
#[cfg(feature = "click_gui")]
pub use table::profiles_changed;
#[cfg(lua_mods)]
pub use table::{Decl, ScriptCommand, install_scripts, resolve_script};

use crate::session::SharedMutex;

#[cfg(not(feature = "click_gui"))]
#[inline(always)]
pub fn intercept(_: &SharedMutex, line: String) -> Option<String> {
    Some(line)
}

#[cfg(not(feature = "click_gui"))]
#[inline(always)]
pub fn is_client_line(_: &str) -> bool {
    false
}

#[cfg(not(feature = "click_gui"))]
#[inline(always)]
pub fn is_builtin_line(_: &str) -> bool {
    false
}

#[cfg(not(feature = "click_gui"))]
#[inline(always)]
pub fn open_key() -> Option<(bevy::prelude::KeyCode, String)> {
    None
}

#[cfg(not(feature = "click_gui"))]
#[inline(always)]
pub fn completion_at(
    _: &str,
    _: usize,
) -> Option<(char, std::sync::Arc<crate::play::commands::CommandTree>)> {
    None
}

#[cfg(not(feature = "click_gui"))]
#[inline(always)]
pub fn generation() -> u64 {
    0
}

#[cfg(not(feature = "click_gui"))]
#[inline(always)]
pub fn key_toggled(_: &SharedMutex, _: impl Into<crate::modules::registry::ModuleIx>) {}

#[cfg(feature = "click_gui")]
pub use on::*;

#[cfg(feature = "click_gui")]
mod on {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

    use super::builtin::{Call, Line, norm, rescued, toggled_line};
    use super::table::{self, Owner};
    use super::tree::Names;
    use super::{SharedMutex, args};
    use crate::lang::{tr, trf};
    use crate::modules::chat_math::show_local_spans;
    use crate::modules::registry::{self, Id, ModuleIx};
    use crate::modules::store;
    use crate::play::commands::CommandTree;

    static FEEDBACK: AtomicBool = AtomicBool::new(false);

    pub fn set_feedback(on: bool) {
        FEEDBACK.store(on, Relaxed);
    }

    pub fn key_toggled(shared: &SharedMutex, id: impl Into<ModuleIx>) {
        if FEEDBACK.load(Relaxed) {
            show(shared, vec![toggled_line(registry::module(id))]);
        }
    }

    const DEFAULT_PREFIX: &str = ".";

    pub fn check_prefix(p: &str) -> Result<(), String> {
        let Some(first) = p.chars().next() else {
            return Err(tr!("commands.prefix_check.empty").to_string());
        };
        if first == '/' {
            return Err(tr!("commands.prefix_check.slash").to_string());
        }
        if first.is_alphanumeric() {
            return Err(tr!("commands.prefix_check.alnum").to_string());
        }
        if p.chars().any(char::is_whitespace) {
            return Err(tr!("commands.prefix_check.space").to_string());
        }
        if p.chars().count() > 4 {
            return Err(tr!("commands.prefix_check.too_long").to_string());
        }
        Ok(())
    }

    pub fn prefix() -> String {
        let slot = registry::commands::PREFIX.0 as usize;
        store().with_text(slot, |p| {
            if check_prefix(p).is_ok() {
                p.to_string()
            } else {
                DEFAULT_PREFIX.to_string()
            }
        })
    }

    fn split<'a>(line: &'a str, prefix: &str) -> Option<(String, &'a str)> {
        let body = line.strip_prefix(prefix)?;
        let first = body.chars().next()?;
        if !(first.is_alphanumeric() || first == '_') {
            return None;
        }
        let end = body.find(char::is_whitespace).unwrap_or(body.len());
        Some((body[..end].to_lowercase(), body[end..].trim_start()))
    }

    fn show(shared: &SharedMutex, lines: Vec<Line>) {
        if lines.is_empty() {
            return;
        }
        let mut s = shared.lock().unwrap();
        for line in lines {
            show_local_spans(&mut s.session, line.0);
        }
    }

    fn plain(line: &str) -> bool {
        line.chars()
            .next()
            .is_none_or(|c| c == '/' || c.is_alphanumeric() || c.is_whitespace())
    }

    pub fn intercept(shared: &SharedMutex, line: String) -> Option<String> {
        if plain(&line) {
            return Some(line);
        }
        let s = store();
        if !s.enabled(Id::Commands) {
            return Some(line);
        }
        let prefix = prefix();
        let Some((name, raw)) = split(&line, &prefix) else {
            return Some(line);
        };
        let table = table::table();
        let Some((cmd, name)) = rescued(&name, |n| table.find(n).map(|c| (c, n.to_string())))
        else {
            show(
                shared,
                vec![Line::error(trf!("commands.unknown", prefix, name))],
            );
            return None;
        };
        match &cmd.owner {
            Owner::Builtin(b) => {
                let toks = match args::tokens(raw) {
                    Ok(t) => t,
                    Err(_) if b.shape.raw_args() => Vec::new(),
                    Err(e) => {
                        show(shared, vec![Line::error(e)]);
                        return None;
                    }
                };
                let mut call = Call {
                    raw,
                    toks,
                    table: &table,
                    prefix: &prefix,
                    out: Vec::new(),
                    send: None,
                    edit: None,
                    shared,
                };
                (b.run)(&mut call);
                crate::modules::flush_changed();
                let Call {
                    out, send, edit, ..
                } = call;
                show(shared, out);
                if let Some(edit) = edit {
                    let action = crate::session::InvAction::ItemEdit(Box::new(edit));
                    shared.lock().unwrap().session.inv_actions.push(action);
                }
                send
            }
            Owner::Script(sc) => {
                if !s.enabled(sc.module) {
                    let m = registry::module(sc.module);
                    let why = trf!("commands.script_off", m.label(), prefix, norm(m.name));
                    show(shared, vec![Line::error(why)]);
                    return None;
                }
                #[cfg(lua_mods)]
                crate::modules::script::command_typed(name, raw.to_string());
                #[cfg(not(lua_mods))]
                let _ = name;
                None
            }
        }
    }

    pub fn open_key() -> Option<(bevy::prelude::KeyCode, String)> {
        use bevy::prelude::KeyCode;
        if !store().enabled(Id::Commands) {
            return None;
        }
        let p = prefix();
        let key = match p.chars().next()? {
            '.' => KeyCode::Period,
            ',' => KeyCode::Comma,
            '-' => KeyCode::Minus,
            '=' => KeyCode::Equal,
            ';' => KeyCode::Semicolon,
            '\'' => KeyCode::Quote,
            '`' => KeyCode::Backquote,
            '[' => KeyCode::BracketLeft,
            ']' => KeyCode::BracketRight,
            '\\' => KeyCode::Backslash,
            _ => return None,
        };
        Some((key, p))
    }

    pub fn is_client_line(line: &str) -> bool {
        !plain(line) && store().enabled(Id::Commands) && split(line, &prefix()).is_some()
    }

    pub fn is_builtin_line(line: &str) -> bool {
        if plain(line) || !store().enabled(Id::Commands) {
            return false;
        }
        let Some((name, _)) = split(line, &prefix()) else {
            return false;
        };
        let table = table::table();
        rescued(&name, |n| {
            table.find(n).map(|c| matches!(c.owner, Owner::Builtin(_)))
        }) == Some(true)
    }

    pub fn completion_at(line: &str, cursor: usize) -> Option<(char, Arc<CommandTree>)> {
        #[cfg(feature = "multi_language")]
        let names = if line.chars().skip(cursor).any(|c| !c.is_whitespace()) {
            Names::Both
        } else {
            super::tree::for_line(&line.chars().take(cursor).collect::<String>())
        };
        #[cfg(not(feature = "multi_language"))]
        let names = {
            let _ = (line, cursor);
            Names::English
        };
        completion_from(names)
    }

    fn completion_from(names: Names) -> Option<(char, Arc<CommandTree>)> {
        if !store().enabled(Id::Commands) {
            return None;
        }
        let p = prefix();
        let mut chars = p.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => Some((c, table::tree(names))),
            _ => None,
        }
    }

    pub fn generation() -> u64 {
        let on = store().enabled(Id::Commands);
        let slot = registry::commands::PREFIX.0 as usize;
        let first = |p: &str| {
            if check_prefix(p).is_ok() {
                p.chars().next()
            } else {
                DEFAULT_PREFIX.chars().next()
            }
        };
        let lead = if on {
            store().with_text(slot, first).map_or(0, u64::from)
        } else {
            0
        };
        (table::generation() as u64) << 33 | lead << 1 | on as u64
    }
}
