use super::{COLUMN_GAP, HEADER_H, ROW_GAP, WIDGET_W, World, category_header};
use crate::gui::ScreenCtx;
use crate::gui::op_blocks::{cycle, on_off};
use crate::gui::options::generic_value;
use crate::gui::painter::Painter;
use crate::gui::tooltip::{label, translate};
use crate::gui::widgets::{Button, WIDGET_HEIGHT};
use crate::gui::worlds::lan::PortField;
use crate::modules::chat_math::show_local_events;
use crate::play::dialog::Click;
use crate::session::SharedMutex;
use crate::singleplayer::backed::{Control, is_backed};
use crate::singleplayer::backend;
use crate::text::events::{Hover, SpanEvent};
use crate::text::{GREEN, Span, Style, WHITE};

#[derive(Default)]
pub(super) struct State {
    initial_lan: bool,
    wanted_lan: bool,
    port: PortField,
    initial_guest_commands: bool,
    wanted_guest_commands: bool,
    initial_force_game_mode: bool,
    wanted_force_game_mode: bool,
}

impl State {
    pub(super) fn new(world: &World) -> State {
        let lan = &world.lan;
        let mut st = State {
            initial_lan: lan.port.is_some(),
            wanted_lan: lan.port.is_some(),
            port: PortField::new(lan.port),
            initial_guest_commands: lan.guest_commands,
            initial_force_game_mode: lan.force_game_mode,
            ..State::default()
        };
        st.update_port_controls();
        st.update_guest_commands(world);
        st
    }

    fn update_port_controls(&mut self) {
        self.port
            .update_controls(self.wanted_lan, label!("lanServer.port"));
    }

    fn update_guest_commands(&mut self, world: &World) {
        self.wanted_guest_commands =
            self.wanted_lan && world.allow_commands() && world.lan.guest_commands;
        self.update_force_game_mode(world);
    }

    fn update_force_game_mode(&mut self, world: &World) {
        self.wanted_force_game_mode = if world.hardcore || !self.wanted_lan {
            true
        } else if self.wanted_guest_commands {
            false
        } else {
            world.lan.force_game_mode
        };
    }

    fn port_changed(&self) -> bool {
        self.wanted_lan && self.port.changed()
    }

    pub(super) fn changed(&self) -> bool {
        self.wanted_lan != self.initial_lan
            || self.wanted_guest_commands != self.initial_guest_commands
            || self.wanted_force_game_mode != self.initial_force_game_mode
            || self.port_changed()
    }

    pub(super) fn port_ok(&self) -> bool {
        !self.wanted_lan || self.port.valid()
    }

    pub(super) fn apply(&self, shared: &SharedMutex) {
        if self.wanted_guest_commands != self.initial_guest_commands
            || self.wanted_force_game_mode != self.initial_force_game_mode
        {
            backend::lan_set(self.wanted_guest_commands, self.wanted_force_game_mode);
        }
        if self.wanted_lan == self.initial_lan && !self.port_changed() {
            return;
        }
        if backend::lan_close() {
            say(
                shared,
                translate("menu.multiplayerOptions.publish.stopped", &[]),
            );
        }
        if self.wanted_lan {
            match backend::lan_open(self.port.port()) {
                Some(port) => say_started(shared, port),
                None => say(shared, translate("commands.publish.failed", &[])),
            }
        }
    }

    pub(super) fn draw(
        &mut self,
        p: &mut Painter,
        ctx: &ScreenCtx,
        tip: &mut Option<String>,
        gx: f32,
        mut y: f32,
        world: &World,
    ) {
        category_header(p, label!("options.worldOptions.multiplayer.title"), gx, y);
        y += HEADER_H + ROW_GAP;
        let right = gx + WIDGET_W + COLUMN_GAP;

        let backed = is_backed(Control::OpenToLan);
        let text = generic_value(
            label!("menu.multiplayerOptions.lan"),
            on_off(self.wanted_lan),
        );
        let button = Button {
            active: backed,
            ..Button::new(gx, y, WIDGET_W, WIDGET_HEIGHT, &text)
        };
        if cycle(p, ctx, &button) != 0 {
            self.wanted_lan = !self.wanted_lan;
            self.update_guest_commands(world);
            self.update_port_controls();
        }
        if ctx.hovering(gx, y, WIDGET_W, WIDGET_HEIGHT) {
            *tip = Some(if !backed {
                crate::gui::worlds::unsupported_text()
            } else if self.wanted_lan {
                translate("menu.multiplayerOptions.network.lan.tooltip", &[])
            } else {
                translate("menu.multiplayerOptions.network.off.tooltip", &[])
            });
        }

        self.port.draw(p, ctx, right, y, WIDGET_W, self.wanted_lan);
        if ctx.hovering(right, y, WIDGET_W, WIDGET_HEIGHT) {
            *tip = Some(
                self.port
                    .error_text()
                    .unwrap_or_else(|| translate("lanServer.port", &[])),
            );
        }
        y += WIDGET_HEIGHT + ROW_GAP;

        let allow_commands = world.allow_commands();
        let text = generic_value(
            label!("options.worldOptions.guest.command_access"),
            on_off(self.wanted_guest_commands),
        );
        let button = Button {
            active: self.wanted_lan && allow_commands,
            ..Button::new(gx, y, WIDGET_W, WIDGET_HEIGHT, &text)
        };
        if cycle(p, ctx, &button) != 0 {
            self.wanted_guest_commands = !self.wanted_guest_commands;
            self.update_force_game_mode(world);
        }
        if ctx.hovering(gx, y, WIDGET_W, WIDGET_HEIGHT) {
            let key = if !self.wanted_lan {
                "options.worldOptions.guest.command_access.disabled.scope.tooltip"
            } else if !allow_commands {
                "options.worldOptions.guest.command_access.disabled.commands.tooltip"
            } else {
                "options.worldOptions.guest.command_access.tooltip"
            };
            *tip = Some(translate(key, &[]));
        }

        let text = generic_value(
            label!("options.worldOptions.guest.force_game_mode"),
            on_off(self.wanted_force_game_mode),
        );
        let button = Button {
            active: self.wanted_lan && !self.wanted_guest_commands && !world.hardcore,
            ..Button::new(right, y, WIDGET_W, WIDGET_HEIGHT, &text)
        };
        if cycle(p, ctx, &button) != 0 {
            self.wanted_force_game_mode = !self.wanted_force_game_mode;
        }
        if ctx.hovering(right, y, WIDGET_W, WIDGET_HEIGHT) {
            let key = if world.hardcore {
                "options.worldOptions.guest.force_game_mode.off.hardcore.tooltip"
            } else if !self.wanted_lan {
                "options.worldOptions.guest.force_game_mode.off.scope.tooltip"
            } else if self.wanted_guest_commands {
                "options.worldOptions.guest.force_game_mode.off.commands.tooltip"
            } else if self.wanted_force_game_mode {
                "options.worldOptions.guest.force_game_mode.on.tooltip"
            } else {
                "options.worldOptions.guest.force_game_mode.off.tooltip"
            };
            *tip = Some(translate(key, &[]));
        }
    }
}

fn say(shared: &SharedMutex, text: String) {
    show_local_events(
        &mut shared.lock().unwrap().session,
        vec![Span::colored(text, WHITE)],
        None,
    );
}

fn say_started(shared: &SharedMutex, port: u16) {
    const PORT: char = '\u{0}';
    let bracketed = translate("chat.square_brackets", &[PORT.to_string()]);
    let line = translate("menu.multiplayerOptions.publish.started.lan", &[bracketed]);
    let port = port.to_string();
    let events = vec![SpanEvent {
        click: Some(Click::CopyToClipboard(port.clone())),
        hover: Some(Hover::Lines(vec![vec![Span::colored(
            translate("chat.copy.click", &[]),
            WHITE,
        )]])),
        insertion: Some(port.clone()),
    }];
    let (before, after) = line.split_once(PORT).unwrap_or((line.as_str(), ""));
    let spans = vec![
        Span::colored(before, WHITE),
        Span {
            text: port,
            style: Style {
                event: 1,
                ..Style::colored(GREEN)
            },
        },
        Span::colored(after, WHITE),
    ];
    show_local_events(
        &mut shared.lock().unwrap().session,
        spans,
        Some(events.into()),
    );
}
