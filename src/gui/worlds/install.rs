use crate::gui::assetdownload::SINGLEPLAYER_SIZE;
use crate::gui::confirmlink::draw_box;
use crate::gui::painter::Painter;
use crate::gui::tooltip::label;
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::lang::trf;

#[cfg(target_arch = "wasm32")]
pub(crate) use web::draw;

pub fn open_world_list(state: &mut GuiState) {
    if crate::singleplayer::worldgen_data::available() {
        state.worlds.select.open();
        state.nav = Some(Screen::SelectWorld);
    } else {
        crate::log_info!(
            "worlds",
            "the world generation data is not installed; asking to download it"
        );
        state.nav = Some(Screen::WorldDataPrompt);
    }
}

pub fn draw_data_prompt(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    crate::gui::menu::background(p, ctx.vw, ctx.vh);
    let message = trf!("singleplayer.data.prompt", SINGLEPLAYER_SIZE);
    let buttons = [label!("gui.yes").to_owned(), label!("gui.no").to_owned()];
    let chosen = draw_box(
        p,
        ctx,
        label!("menu.singleplayer"),
        &message,
        None,
        &buttons,
        BUTTON_W,
    );
    match chosen {
        Some(0) => crate::gui::assetdownload::fetch_singleplayer(state),
        Some(_) => state.nav = Some(Screen::Title),
        None if ctx.input.escape => state.nav = Some(Screen::Title),
        None => {}
    }
}

const BUTTON_W: f32 = 100.0;

#[cfg(target_arch = "wasm32")]
mod web {
    use super::{BUTTON_W, open_world_list};
    use crate::gui::assetdownload::of_total;
    use crate::gui::confirmlink::draw_box;
    use crate::gui::level_loading::progress_bar;
    use crate::gui::painter::Painter;
    use crate::gui::tooltip::label;
    use crate::gui::widgets::{Button, WIDGET_HEIGHT};
    use crate::gui::{GuiState, Screen, ScreenCtx};
    use crate::lang::{tr, trf};
    use crate::singleplayer::install::{self, Stage};

    const TITLE_ABOVE: f32 = 50.0;
    const LINE: f32 = 12.0;
    const BAR_BELOW: f32 = 4.0;
    const STATUS_BELOW_BAR: f32 = 8.0;
    const CANCEL_GAP: f32 = 22.0;
    const DETAIL: u32 = 0xA0A0A8;

    const WEBSITE: &str = if cfg!(feature = "mobile_ui") {
        "https://torchclient.com/playmobile"
    } else if cfg!(feature = "click_gui") {
        "https://torchclient.com/play"
    } else {
        "https://torchclient.com/playlegit"
    };

    pub(crate) fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
        crate::gui::menu::background(p, ctx.vw, ctx.vh);
        if install::unsupported_local_page() {
            return unsupported(p, state, ctx);
        }
        let stage = install::stage();
        match &stage {
            Stage::Idle => {
                install::start();
                progress(p, state, ctx, &Stage::Asking);
            }
            Stage::Asking | Stage::Downloading | Stage::Installing => {
                progress(p, state, ctx, &stage)
            }
            Stage::Done => open_world_list(state),
            Stage::Failed(error) => failed(p, state, ctx, error),
        }
    }

    fn progress(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx, stage: &Stage) {
        let cx = (ctx.vw * 0.5).floor();
        let mid = (ctx.vh * 0.5).floor();
        p.text_centered(
            tr!("singleplayer.install.title"),
            cx,
            mid - TITLE_ABOVE,
            0xFFFFFF,
            true,
        );
        p.text_centered(
            tr!("singleplayer.install.about"),
            cx,
            mid - TITLE_ABOVE + 2.0 * LINE,
            DETAIL,
            true,
        );
        p.text_centered(
            tr!("singleplayer.install.kept"),
            cx,
            mid - TITLE_ABOVE + 3.0 * LINE,
            DETAIL,
            true,
        );

        let (done, total) = install::progress();
        let frac = match stage {
            Stage::Installing => 1.0,
            _ if total > 0 => (done as f32 / total as f32).clamp(0.0, 1.0),
            _ => 0.0,
        };
        let bar_top = mid + BAR_BELOW;
        progress_bar(p, cx, bar_top, frac);
        let status = match stage {
            Stage::Asking => tr!("singleplayer.install.looking_up").to_owned(),
            Stage::Installing => tr!("singleplayer.install.installing").to_owned(),
            _ => of_total(done, total),
        };
        let status_y = bar_top + STATUS_BELOW_BAR;
        p.text_centered(&status, cx, status_y, DETAIL, true);

        let x = (cx - BUTTON_W * 0.5).floor();
        let cancel = Button::new(
            x,
            status_y + CANCEL_GAP,
            BUTTON_W,
            WIDGET_HEIGHT,
            label!("gui.cancel"),
        )
        .draw(p, ctx);
        if cancel || ctx.input.escape {
            install::cancel();
            state.nav = Some(Screen::Title);
        }
    }

    fn failed(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx, error: &str) {
        let missing = tr!("singleplayer.web.unavailable");
        let message = format!("{missing}\n{error}");
        let buttons = [
            tr!("install.try_again").to_owned(),
            label!("gui.back").to_owned(),
        ];
        let chosen = draw_box(
            p,
            ctx,
            tr!("singleplayer.install.failed"),
            &message,
            None,
            &buttons,
            BUTTON_W,
        );
        match chosen {
            Some(0) => install::start(),
            Some(_) => leave(state),
            None if ctx.input.escape => leave(state),
            None => {}
        }
    }

    fn unsupported(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
        let site = WEBSITE.trim_start_matches("https://");
        let message = trf!("singleplayer.web.local_message", site);
        let buttons = [
            tr!("singleplayer.web.local_open").to_owned(),
            label!("gui.back").to_owned(),
        ];
        let chosen = draw_box(
            p,
            ctx,
            tr!("singleplayer.web.local_title"),
            &message,
            None,
            &buttons,
            BUTTON_W,
        );
        match chosen {
            Some(0) => crate::platform::url::open(WEBSITE),
            Some(_) => leave(state),
            None if ctx.input.escape => leave(state),
            None => {}
        }
    }

    fn leave(state: &mut GuiState) {
        install::dismiss();
        state.nav = Some(Screen::Title);
    }
}
