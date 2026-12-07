use crate::gui::painter::Painter;
use crate::gui::tooltip::label;
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::singleplayer::backend::{self, Phase};

const HALF_LINE: f32 = 4.0;

pub fn draw_saving(p: &mut Painter, ctx: &ScreenCtx) {
    crate::gui::menu::background(p, ctx.vw, ctx.vh);
    let y = (ctx.vh / 2.0).floor() - HALF_LINE;
    p.text_centered(
        label!("menu.savingLevel"),
        (ctx.vw / 2.0).floor(),
        y,
        0xFFFFFF,
        true,
    );
}

pub fn open(
    folder: &str,
    view_distance: u32,
    loading: &mut crate::gui::level_loading::State,
    nav: &mut Option<Screen>,
) -> Result<(), String> {
    backend::open(folder, view_distance)?;
    loading.begin_connect();
    *nav = Some(Screen::LevelLoading);
    Ok(())
}

pub fn leave(state: &mut GuiState, ended: bool) -> bool {
    if !backend::is_local() {
        return false;
    }
    backend::save_and_quit();
    state.worlds.disconnected_after_saving = ended;
    state.nav = Some(Screen::SavingLevel);
    true
}

pub fn frame(state: &mut GuiState) -> bool {
    let phase = backend::phase();
    backend::set_paused(state.screen.pauses_local_world());
    state.level_loading.server_progress = match &phase {
        Some(Phase::Starting) => Some(0.0),
        Some(Phase::Generating { done, total }) => Some(if *total == 0 {
            0.0
        } else {
            (*done as f32 / *total as f32).min(1.0)
        }),
        Some(Phase::Joining | Phase::Playing) => Some(1.0),
        _ => None,
    };
    match phase {
        Some(Phase::Failed(reason)) => {
            state.disconnect_reason = Some(crate::text::parse_formatted(&reason));
            state.nav = Some(Screen::Disconnected);
            state.worlds.disconnected_local = true;
            true
        }
        Some(Phase::Saving) if state.nav.is_none() && state.screen != Screen::SavingLevel => {
            state.nav = Some(Screen::SavingLevel);
            false
        }
        None if state.screen == Screen::SavingLevel && state.nav.is_none() => {
            let disconnected = std::mem::take(&mut state.worlds.disconnected_after_saving);
            state.worlds.disconnected_local = disconnected;
            state.nav = Some(if disconnected {
                Screen::Disconnected
            } else {
                Screen::Title
            });
            false
        }
        _ => false,
    }
}
