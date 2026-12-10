use std::collections::BTreeMap;
use std::sync::Arc;

use super::chat_math::{GREEN, RED, say, show_local_events};
use super::registry::{self, Id, login_manager as setting};
use super::{commands, store};
use crate::client::bot::username;
use crate::lang::{tr, trf};
use crate::platform::storage::LOGINS;
use crate::play::dialog::Click;
use crate::session::SharedMutex;
use crate::text::events::{Hover, SpanEvent};
use crate::text::{Span, Style, WHITE};

const SLOTS: usize = 3;

type Logins = BTreeMap<String, BTreeMap<String, Vec<String>>>;

#[derive(Default)]
pub struct Login {
    done: bool,
    clear: Option<bool>,
}

fn load() -> Result<Logins, String> {
    let logins = match LOGINS.load() {
        Some(text) => serde_json::from_str(&text).ok(),
        #[cfg(not(target_arch = "wasm32"))]
        None if LOGINS.path().exists() => None,
        None => Some(Logins::new()),
    };
    logins.ok_or_else(|| tr!("commands.login.damaged").to_string())
}

fn save(logins: &Logins) {
    LOGINS.store(&serde_json::to_string(logins).unwrap_or_default());
}

fn server(shared: &SharedMutex) -> Result<String, String> {
    let s = shared.lock().unwrap();
    let address = s
        .session
        .current_address
        .as_ref()
        .map(|a| a.trim().to_lowercase());
    address.ok_or_else(|| tr!("commands.server.offline").to_string())
}

fn current(shared: &SharedMutex) -> Result<Option<String>, String> {
    let server = server(shared)?;
    let logins = load()?;
    Ok(logins
        .get(&server)
        .and_then(|accounts| accounts.get(&username())?.first().cloned()))
}

fn send(shared: &SharedMutex, password: &str) {
    let mut s = shared.lock().unwrap();
    s.session.login.done = true;
    s.session.outgoing_chat.push(format!("/login {password}"));
}

fn ask(shared: &SharedMutex, text: String, button: &str, args: &str, tip: Option<&str>) {
    let click = Click::Client(format!("{}login {args}", commands::prefix()));
    let hover = tip.map(|tip| Hover::Lines(vec![vec![Span::colored(tip.to_string(), WHITE)]]));
    let events = vec![SpanEvent {
        click: Some(click),
        hover,
        insertion: None,
    }];
    let mut style = Style::colored(GREEN);
    style.event = 1;
    let spans = vec![
        Span::colored(text, WHITE),
        Span {
            text: format!(" [{button}]"),
            style,
        },
    ];
    show_local_events(
        &mut shared.lock().unwrap().session,
        spans,
        Some(Arc::from(events)),
    );
}

pub fn typed(shared: &SharedMutex, line: &str) {
    if !store().enabled(Id::LoginManager) {
        return;
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let password = match *words.as_slice() {
        ["/login", password] => password,
        ["/register", password, again] if password == again => password,
        _ => return,
    };
    shared.lock().unwrap().session.login.done = true;
    if !store().enabled(Id::Commands) {
        return;
    }
    if let (Ok(server), Ok(saved)) = (server(shared), current(shared))
        && saved.as_deref() != Some(password)
    {
        let text = trf!("commands.login.ask_save", server);
        let tip = tr!("commands.login.save_tip");
        ask(
            shared,
            text,
            tr!("commands.login.save"),
            &format!("add {password}"),
            Some(tip),
        );
    }
}

pub fn received(shared: &SharedMutex, line: &str) {
    let s = store();
    if !s.enabled(Id::LoginManager) || !s.flag(setting::AUTO) {
        return;
    }
    let prompt = s.text(setting::PROMPT).trim().to_lowercase();
    if prompt.is_empty()
        || !line.to_lowercase().contains(&prompt)
        || shared.lock().unwrap().session.login.done
    {
        return;
    }
    if let Ok(Some(password)) = current(shared) {
        send(shared, &password);
    }
}

pub fn command(shared: &SharedMutex, raw: &str) {
    match run(shared, raw) {
        Ok(Some(text)) => say(shared, WHITE, text),
        Ok(None) => {}
        Err(text) => say(shared, RED, text),
    }
}

fn run(shared: &SharedMutex, raw: &str) -> Result<Option<String>, String> {
    if !store().enabled(Id::LoginManager) {
        return Err(trf!(
            "commands.module_off",
            registry::module(Id::LoginManager).label()
        ));
    }
    let pending = shared.lock().unwrap().session.login.clear.take();
    let words: Vec<&str> = raw.split_whitespace().collect();
    match *words.as_slice() {
        [] => {
            let password = current(shared)?;
            let password =
                password.ok_or_else(|| trf!("commands.login.none", commands::prefix()))?;
            send(shared, &password);
            Ok(None)
        }
        ["add", password] => add(shared, password).map(Some),
        ["clear"] => {
            let text = trf!("commands.login.ask_clear", server(shared)?);
            shared.lock().unwrap().session.login.clear = Some(false);
            ask(
                shared,
                text,
                tr!("commands.login.confirm"),
                "confirm server",
                None,
            );
            Ok(None)
        }
        ["clear", "all"] => {
            shared.lock().unwrap().session.login.clear = Some(true);
            let text = tr!("commands.login.ask_clear_all").to_string();
            ask(
                shared,
                text,
                tr!("commands.login.confirm"),
                "confirm all",
                None,
            );
            Ok(None)
        }
        ["confirm"] | ["confirm", "server" | "all"] => {
            let all = match (pending, words.get(1)) {
                (Some(all), None) => all,
                (Some(all), Some(&what)) if all == (what == "all") => all,
                _ => return Err(tr!("commands.login.nothing").to_string()),
            };
            let mut logins = Logins::new();
            if !all {
                logins = load()?;
                logins.remove(&server(shared)?);
            }
            save(&logins);
            Ok(Some(tr!("commands.login.cleared").to_string()))
        }
        _ => Err(trf!("commands.login.usage_line", commands::prefix())),
    }
}

fn add(shared: &SharedMutex, password: &str) -> Result<String, String> {
    let mut logins = load()?;
    let list = logins
        .entry(server(shared)?)
        .or_default()
        .entry(username())
        .or_default();
    match list.iter().position(|p| p == password) {
        Some(i) => list[..=i].rotate_right(1),
        None if list.len() >= SLOTS => {
            return Err(trf!("commands.login.full", SLOTS, commands::prefix()));
        }
        None => list.insert(0, password.to_string()),
    }
    let used = list.len();
    save(&logins);
    Ok(if used >= SLOTS {
        trf!("commands.login.saved_full", SLOTS, commands::prefix())
    } else {
        trf!("commands.login.saved", used, SLOTS)
    })
}
