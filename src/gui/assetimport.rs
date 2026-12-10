use std::sync::atomic::{AtomicBool, Ordering};

use crate::client::assets;
use crate::client::assets::transfer::{self, Part};
use crate::gui::confirmlink::{LINK_BUTTON_WIDTH, draw_box};
use crate::gui::painter::Painter;
use crate::gui::tooltip::label;
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::lang::{tr, trf};
use crate::platform::storage::IMPORT_PROMPT;

const DISMISSED: &str = "1";

static ASKED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
pub struct State {
    missing: Vec<Part>,
    outcome: Option<Result<String, String>>,
    pub reset: bool,
}

pub(crate) fn take_prompt(state: &mut GuiState) -> bool {
    if ASKED.swap(true, Ordering::Relaxed) || !crate::platform::url::page_is_local() || dismissed()
    {
        return false;
    }
    let missing = transfer::failed();
    if missing.is_empty() {
        return false;
    }
    state.asset_import.missing = missing;
    state.asset_import.outcome = None;
    true
}

pub(crate) fn dismissed() -> bool {
    IMPORT_PROMPT.load().is_some_and(|s| s.trim() == DISMISSED)
}

pub(crate) fn reset() {
    IMPORT_PROMPT.store("");
    ASKED.store(true, Ordering::Relaxed);
}

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    if let Some(bytes) = crate::platform::upload::take_assets() {
        state.asset_import.outcome = Some(match transfer::import_into_running(&bytes) {
            Ok(line) => {
                IMPORT_PROMPT.store(DISMISSED);
                Ok(line)
            }
            Err(e) => Err(trf!("options_screen.import_failed", e.long())),
        });
    }
    if ctx.input.escape {
        state.nav = Some(Screen::Title);
        return;
    }
    match &state.asset_import.outcome {
        Some(Ok(line)) => {
            let line = line.clone();
            draw_imported(p, state, ctx, &line);
        }
        _ => draw_offer(p, state, ctx),
    }
}

fn draw_offer(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    let missing: Vec<&str> = state
        .asset_import
        .missing
        .iter()
        .map(|part| part.caption())
        .collect();
    let message = trf!("title.import_prompt.message", missing.join(", "));
    let buttons = [
        tr!("title.import_prompt.import").to_owned(),
        tr!("title.import_prompt.socials").to_owned(),
        tr!("title.import_prompt.not_now").to_owned(),
    ];
    let failed = match &state.asset_import.outcome {
        Some(Err(line)) => Some(line.as_str()),
        _ => None,
    };
    let title = tr!("title.import_prompt.title");
    match draw_box(p, ctx, title, &message, failed, &buttons, LINK_BUTTON_WIDTH) {
        Some(0) => crate::platform::upload::choose_assets(),
        Some(1) => {
            state.credits_parent = Screen::AssetImport;
            state.nav = Some(Screen::Credits);
        }
        Some(_) => {
            IMPORT_PROMPT.store(DISMISSED);
            state.nav = Some(Screen::Title);
        }
        None => {}
    }
}

fn draw_imported(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx, line: &str) {
    let reload = assets::needs_restart();
    let buttons = if reload {
        vec![
            tr!("title.import_prompt.reload").to_owned(),
            tr!("title.import_prompt.later").to_owned(),
        ]
    } else {
        vec![label!("gui.done").to_owned()]
    };
    let title = tr!("title.import_prompt.imported");
    match draw_box(p, ctx, title, line, None, &buttons, LINK_BUTTON_WIDTH) {
        Some(0) if reload => assets::keep_and_reload(),
        Some(_) => state.nav = Some(Screen::Title),
        None => {}
    }
}
