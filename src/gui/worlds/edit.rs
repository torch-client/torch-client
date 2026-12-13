use crate::gui::menu;
use crate::gui::painter::Painter;
use crate::gui::toast::{SystemId, ToastEvent, ToastSettings};
use crate::gui::tooltip::{label, translate};
use crate::gui::widgets::{Button, TextBox, WIDGET_HEIGHT};
use crate::gui::worlds::back_to_list;
use crate::gui::{GuiState, Screen, ScreenCtx};
use crate::singleplayer::backed::{Control, is_backed};
use crate::singleplayer::store::{self, WorldSummary};
use crate::text::Style;

const TITLE_Y: f32 = 15.0;
const WIDTH: f32 = 200.0;
const HALF_WIDTH: f32 = 98.0;
const ROW_SPACING: f32 = 4.0;
const NAME_MAX_LEN: usize = 32;
const GRAY: u32 = 0xAAAAAA;
const RED: u32 = 0xFF5555;
const MIB: f64 = 1_048_576.0;
const HAS_FOLDER: bool = !cfg!(target_arch = "wasm32");

const LABEL_Y: f32 = 25.0;
const NAME_Y: f32 = 39.0;
const FIRST_ROW_Y: f32 = 64.0;
const ROW_STEP: f32 = 25.0;

#[derive(Default)]
pub struct State {
    folder: String,
    name: TextBox,
    has_icon: bool,
    error: Option<String>,
}

impl State {
    pub(crate) fn typing(&self) -> bool {
        self.name.focused
    }

    pub fn open(&mut self, world: &WorldSummary) {
        self.folder = world.folder.clone();
        self.name = TextBox::bordered(NAME_MAX_LEN, "");
        self.name.set_text(&world.settings.name);
        self.name.focus();
        self.has_icon = world.icon.is_some();
        self.error = None;
        store::measure(&world.folder);
    }
}

#[derive(Clone, Copy)]
enum Action {
    Rename,
    Close,
    ResetIcon,
    OpenFolder,
    Backup,
    BackupFolder,
    #[cfg(target_os = "android")]
    Export,
    Optimize,
}

pub fn draw(p: &mut Painter, state: &mut GuiState, ctx: &ScreenCtx) {
    menu::background(p, ctx.vw, ctx.vh);

    let edit = &mut state.worlds.edit;

    let optimize = (
        label!("selectWorld.edit.optimize"),
        true,
        true,
        Action::Optimize,
    );
    let mut rows = vec![
        vec![(
            label!("selectWorld.edit.resetIcon"),
            edit.has_icon,
            is_backed(Control::ResetIcon),
            Action::ResetIcon,
        )],
        vec![(
            label!("selectWorld.edit.openFolder"),
            true,
            HAS_FOLDER,
            Action::OpenFolder,
        )],
        vec![(
            label!("selectWorld.edit.backup"),
            true,
            is_backed(Control::Backup),
            Action::Backup,
        )],
        vec![(
            label!("selectWorld.edit.backupFolder"),
            true,
            HAS_FOLDER,
            Action::BackupFolder,
        )],
    ];
    #[cfg(target_os = "android")]
    rows.push(vec![
        (
            crate::lang::tr!("singleplayer.export.button"),
            !super::transfer::exporting(),
            true,
            Action::Export,
        ),
        optimize,
    ]);
    #[cfg(not(target_os = "android"))]
    rows.push(vec![optimize]);

    let spacer_y = FIRST_ROW_Y + rows.len() as f32 * ROW_STEP;
    let bottom_row_y = spacer_y + ROW_STEP;
    let layout_h = bottom_row_y + WIDGET_HEIGHT;
    let x = ((ctx.vw - WIDTH) / 2.0).trunc();
    let top = ((ctx.vh - layout_h) / 2.0).trunc();

    let mut action = None;
    let mut unsupported_hover = false;
    let mut optimize_hover = false;

    p.text_plain(
        label!("selectWorld.enterName"),
        x,
        top + LABEL_Y,
        GRAY,
        true,
    );
    edit.name
        .update(p, ctx, x, top + NAME_Y, WIDTH, WIDGET_HEIGHT);
    let can_save = !is_blank(&edit.name.text);

    for (i, row) in rows.iter().enumerate() {
        let y = top + FIRST_ROW_Y + i as f32 * ROW_STEP;
        let w = if row.len() > 1 { HALF_WIDTH } else { WIDTH };
        for (j, &(text, active, backed, act)) in row.iter().enumerate() {
            let bx = x + j as f32 * (HALF_WIDTH + ROW_SPACING);
            let button = Button {
                active: active && backed,
                ..Button::new(bx, y, w, WIDGET_HEIGHT, text)
            };
            if !backed && ctx.hovering(bx, y, w, WIDGET_HEIGHT) {
                unsupported_hover = true;
            }
            if matches!(act, Action::Optimize) && ctx.hovering(bx, y, w, WIDGET_HEIGHT) {
                optimize_hover = true;
            }
            if button.draw(p, ctx) {
                action = Some(act);
            }
        }
    }

    let row_y = top + bottom_row_y;
    let save = Button {
        active: can_save,
        ..Button::new(
            x,
            row_y,
            HALF_WIDTH,
            WIDGET_HEIGHT,
            label!("selectWorld.edit.save"),
        )
    };
    if save.draw(p, ctx) {
        action = Some(Action::Rename);
    }
    let cancel = Button::new(
        x + HALF_WIDTH + ROW_SPACING,
        row_y,
        HALF_WIDTH,
        WIDGET_HEIGHT,
        label!("gui.cancel"),
    );
    if cancel.draw(p, ctx) || ctx.input.escape {
        action = Some(Action::Close);
    }
    if ctx.input.enter && edit.name.focused && can_save {
        action = Some(Action::Rename);
    }

    if let Some(error) = &edit.error {
        p.text_centered(error, ctx.vw / 2.0, top + spacer_y + 6.0, RED, true);
    }
    p.text_centered(
        label!("selectWorld.edit.title"),
        ctx.vw / 2.0,
        TITLE_Y,
        0xFFFFFF,
        true,
    );

    if unsupported_hover {
        super::unsupported_tip(p, ctx);
    } else if optimize_hover {
        let tip = match store::measured(&edit.folder) {
            Some(bytes) => crate::lang::trf!(
                "singleplayer.size.tip",
                format!("{:.1}", bytes as f64 / MIB)
            ),
            None => crate::lang::tr!("singleplayer.size.measuring").to_owned(),
        };
        super::hover_tooltip(p, ctx, &tip);
    }

    match action {
        Some(Action::Rename) => match store::rename(&edit.folder, &edit.name.text) {
            Ok(()) => back_to_list(state),
            Err(e) => edit.error = Some(e),
        },
        Some(Action::Close) => back_to_list(state),
        Some(Action::ResetIcon) => match store::reset_icon(&edit.folder) {
            Ok(()) => edit.has_icon = false,
            Err(e) => edit.error = Some(e),
        },
        #[cfg(not(target_arch = "wasm32"))]
        Some(Action::OpenFolder) => {
            crate::platform::url::open_folder(&store::world_dir(&edit.folder))
        }
        #[cfg(not(target_arch = "wasm32"))]
        Some(Action::BackupFolder) => crate::platform::url::open_folder(&store::backups_dir()),
        #[cfg(target_arch = "wasm32")]
        Some(Action::OpenFolder | Action::BackupFolder) => {}
        #[cfg(target_os = "android")]
        Some(Action::Export) => super::transfer::export(&edit.folder),
        Some(Action::Backup) => {
            let folder = edit.folder.clone();
            backup_and_toast(p, state, &folder);
            back_to_list(state);
        }
        Some(Action::Optimize) => {
            let (folder, name) = (edit.folder.clone(), edit.name.text.clone());
            state.worlds.optimize.open(&folder, &name);
            state.nav = Some(Screen::WorldOptimize);
        }
        None => {}
    }
}

pub(super) fn backup_and_toast(p: &Painter, state: &mut GuiState, folder: &str) {
    let toast = backup_toast(folder);
    let settings = ToastSettings::from_state(state);
    state.toasts.ingest(vec![toast], &p.atlas.font, settings);
}

fn backup_toast(folder: &str) -> ToastEvent {
    let (title, message) = match store::backup(folder) {
        Ok(size) => {
            let mib = (size as f64 / MIB).ceil() as i64;
            (
                translate("selectWorld.edit.backupCreated", &[folder.to_string()]),
                translate("selectWorld.edit.backupSize", &[mib.to_string()]),
            )
        }
        Err(e) => (translate("selectWorld.edit.backupFailed", &[]), e),
    };
    ToastEvent::System {
        id: SystemId::WorldBackup,
        title: crate::text::styled(&title, Style::default()),
        message: crate::text::styled(&message, Style::default()),
        multiline: false,
    }
}

fn is_blank(s: &str) -> bool {
    s.chars().all(char::is_whitespace)
}
