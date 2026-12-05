use crate::gui::menu;
use crate::gui::painter::Painter;
use crate::gui::tooltip::{label, translate};
use crate::gui::widgets::{self, Button, WIDGET_HEIGHT};
use crate::gui::worlds::back_to_list;
use crate::gui::{GuiState, ScreenCtx};
use crate::singleplayer::backed::{Control, is_backed};
use crate::singleplayer::store::{BackupStatus, WorldSummary};
use crate::text::LINE_HEIGHT;

const TITLE_Y: f32 = 50.0;
const MESSAGE_Y: f32 = 70.0;
const MESSAGE_INSET: f32 = 50.0;
const PROCEED_Y: f32 = 100.0;
const CANCEL_Y: f32 = 124.0;
#[cfg(target_os = "android")]
const EXPORT_Y: f32 = 148.0;
const BUTTON_W: f32 = 150.0;
const SEVERE_COLOR: u32 = 0xDF5050;

#[derive(Default)]
pub struct State {
    folder: String,
    world_version: String,
    downgrade: bool,
}

impl State {
    pub fn open_if_needed(&mut self, world: &WorldSummary) -> bool {
        let downgrade = match world.backup_status(crate::ASSET_VERSION) {
            BackupStatus::None => return false,
            BackupStatus::FileFixingRequired => false,
            BackupStatus::Downgrade => true,
        };
        self.folder = world.folder.clone();
        self.world_version = if world.version.is_empty() {
            label!("selectWorld.versionUnknown").to_owned()
        } else {
            world.version.clone()
        };
        self.downgrade = downgrade;
        true
    }
}

#[derive(Clone, Copy)]
enum Action {
    Proceed {
        backup: bool,
    },
    Cancel,
    #[cfg(target_os = "android")]
    Export,
}

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    menu::background(p, ctx.vw, ctx.vh);
    let cx = (ctx.vw / 2.0).floor();
    let st = &state.worlds.backup_confirm;

    let (title, title_color, description) = if st.downgrade {
        let args = [st.world_version.clone(), crate::ASSET_VERSION.to_owned()];
        (
            label!("selectWorld.backupQuestion.downgrade"),
            SEVERE_COLOR,
            translate("selectWorld.backupWarning.downgrade", &args),
        )
    } else {
        let text = label!("selectWorld.backupWarning.file_fixing_required").to_owned();
        (
            label!("selectWorld.backupQuestion.file_fixing_required"),
            0xFFFFFF,
            text,
        )
    };

    let lines = widgets::wrap(p, &[description.as_str()], ctx.vw - MESSAGE_INSET + 4.0);
    let text_size = (lines.len() as f32 + 1.0) * LINE_HEIGHT;
    #[cfg(target_os = "android")]
    let last_y = EXPORT_Y;
    #[cfg(not(target_os = "android"))]
    let last_y = CANCEL_Y;
    let block_h = last_y + text_size + WIDGET_HEIGHT - TITLE_Y;
    let dy = ((ctx.vh - block_h) * 0.5).floor().max(0.0) - TITLE_Y;

    let mut action = None;
    let mut unsupported_hover = false;

    let backed = is_backed(Control::Backup);
    let row_y = PROCEED_Y + text_size + dy;
    let proceed_buttons = [
        (
            cx - 155.0,
            label!("selectWorld.backupJoinConfirmButton"),
            true,
            backed,
        ),
        (
            cx - 155.0 + 160.0,
            label!("selectWorld.backupJoinSkipButton"),
            false,
            true,
        ),
    ];
    for (x, text, backup, active) in proceed_buttons {
        let button = Button {
            active,
            ..Button::new(x, row_y, BUTTON_W, WIDGET_HEIGHT, text)
        };
        if button.draw(p, ctx) {
            action = Some(Action::Proceed { backup });
        }
        if !active && ctx.hovering(x, row_y, BUTTON_W, WIDGET_HEIGHT) {
            unsupported_hover = true;
        }
    }

    let cancel = Button::new(
        cx - 155.0 + 80.0,
        CANCEL_Y + text_size + dy,
        BUTTON_W,
        WIDGET_HEIGHT,
        label!("gui.cancel"),
    );
    if cancel.draw(p, ctx) || ctx.input.escape {
        action = Some(Action::Cancel);
    }

    #[cfg(target_os = "android")]
    {
        let text = crate::lang::tr!("singleplayer.export.button");
        let export = Button {
            active: !super::transfer::exporting(),
            ..Button::new(
                cx - 155.0 + 80.0,
                EXPORT_Y + text_size + dy,
                BUTTON_W,
                WIDGET_HEIGHT,
                text,
            )
        };
        if export.draw(p, ctx) {
            action = Some(Action::Export);
        }
    }

    p.text_centered(title, cx, TITLE_Y + dy, title_color, true);
    for (i, line) in lines.iter().enumerate() {
        p.text_centered(
            line,
            cx,
            MESSAGE_Y + dy + i as f32 * LINE_HEIGHT,
            0xFFFFFF,
            true,
        );
    }

    if unsupported_hover {
        super::unsupported_tip(p, ctx);
    }

    match action {
        Some(Action::Proceed { backup }) => {
            let folder = state.worlds.backup_confirm.folder.clone();
            if backup {
                super::edit::backup_and_toast(p, state, &folder);
            }
            let view_distance = state.options.render_distance;
            if let Err(e) = super::session::open(
                &folder,
                view_distance,
                &mut state.level_loading,
                &mut state.nav,
            ) {
                state
                    .worlds
                    .select
                    .show_message(label!("selectWorld.unable_to_load").to_owned(), e);
                back_to_list(state);
            }
        }
        Some(Action::Cancel) => back_to_list(state),
        #[cfg(target_os = "android")]
        Some(Action::Export) => super::transfer::export(&state.worlds.backup_confirm.folder),
        None => {}
    }
}
