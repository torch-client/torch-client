use azalea::ecs::prelude::*;
use azalea_protocol::common::server_links::{KnownLinkKind, ServerLinkEntry, ServerLinkKind};
use azalea_protocol::common::tags::TagMap;
use azalea_protocol::packets::config::ClientboundConfigPacket;

use crate::SHARED;
use crate::log_warn;
use crate::play::dialog;
use crate::session::ServerLink;

pub(crate) fn links(entries: &[ServerLinkEntry]) -> Vec<ServerLink> {
    entries
        .iter()
        .map(|entry| ServerLink {
            label: match &entry.kind {
                ServerLinkKind::Component(text) => crate::client::chat_text::to_spans(text),
                ServerLinkKind::Known(kind) => {
                    crate::text::styled(known_link_name(*kind), crate::text::Style::default())
                }
            },
            url: entry.link.clone(),
        })
        .collect()
}

fn known_link_name(kind: KnownLinkKind) -> &'static str {
    match kind {
        KnownLinkKind::BugReport => "Report Server Bug",
        KnownLinkKind::CommunityGuidelines => "Community Guidelines",
        KnownLinkKind::Support => "Support",
        KnownLinkKind::Status => "Status",
        KnownLinkKind::Feedback => "Feedback",
        KnownLinkKind::Community => "Community",
        KnownLinkKind::Website => "Website",
        KnownLinkKind::Forums => "Forums",
        KnownLinkKind::News => "News",
        KnownLinkKind::Announcements => "Announcements",
    }
}

pub(crate) fn update_tags(tags: &TagMap) {
    crate::client::recipes::set_item_tags(tags);
    crate::client::block_tags::set(tags);
    let Some(entries) = tags.get(&azalea_registry::identifier::Identifier::new("dialog")) else {
        return;
    };
    dialog::set_tags(
        entries
            .iter()
            .map(|tag| (tag.name.to_string(), tag.elements.clone())),
    );
}

pub(crate) struct ConfigRelayPlugin;

impl azalea::app::Plugin for ConfigRelayPlugin {
    fn build(&self, app: &mut azalea::app::App) {
        app.add_systems(
            azalea::app::Update,
            (relay_config_packets, send_dialog_submits),
        );
    }
}

fn relay_config_packets(
    mut events: MessageReader<azalea::packet::config::ReceiveConfigPacketEvent>,
    worlds: Query<&azalea::local_player::WorldHolder>,
) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    for event in events.read() {
        match event.packet.as_ref() {
            ClientboundConfigPacket::ShowDialog(p) => {
                let Ok(world) = worlds.get(event.entity) else {
                    continue;
                };
                let parsed = {
                    let world = world.shared.read();
                    dialog::parse_direct(&p.dialog, &world.registries)
                };
                if let Some(parsed) = parsed {
                    shared.lock().unwrap().session.dialog_show = Some(parsed);
                }
            }
            ClientboundConfigPacket::PostEffects(p) => {
                crate::client::tracking::set_post_effects(
                    p.post_effects.iter().map(ToString::to_string).collect(),
                );
            }
            ClientboundConfigPacket::ClearDialog(_) => {
                shared.lock().unwrap().session.dialog_clear = true;
            }
            ClientboundConfigPacket::ServerLinks(p) => {
                shared.lock().unwrap().session.server_links = links(&p.links);
            }
            ClientboundConfigPacket::UpdateTags(p) => update_tags(&p.tags),
            ClientboundConfigPacket::CustomPayload(p) => {
                #[cfg(voice_chat)]
                crate::voice_chat::config_payload(&p.identifier.to_string(), &p.data);
                brand(shared, &p.identifier, &p.data);
            }
            ClientboundConfigPacket::UpdateEnabledFeatures(p) => {
                crate::client::tracking::MINECART_IMPROVEMENTS.store(
                    has_minecart_improvements(&p.features),
                    std::sync::atomic::Ordering::Relaxed,
                );
                crate::client::tracking::VANILLA_FEATURES.store(
                    has_feature(&p.features, "minecraft:vanilla"),
                    std::sync::atomic::Ordering::Relaxed,
                );
            }
            _ => {}
        }
    }
}

pub(crate) fn brand(
    shared: &crate::session::SharedMutex,
    channel: &azalea_registry::identifier::Identifier,
    data: &[u8],
) {
    use azalea_buf::AzBuf;
    if *channel != azalea_registry::identifier::Identifier::new("minecraft:brand") {
        return;
    }
    match String::azalea_read(&mut std::io::Cursor::new(data)) {
        Ok(name) => shared.lock().unwrap().session.server_info.brand = Some(name),
        Err(e) => log_warn!("net", "unreadable server brand: {e}"),
    }
}

fn has_minecart_improvements(features: &[azalea_registry::identifier::Identifier]) -> bool {
    has_feature(features, "minecraft:minecart_improvements")
}

fn has_feature(features: &[azalea_registry::identifier::Identifier], flag: &str) -> bool {
    let flag = azalea_registry::identifier::Identifier::new(flag);
    features.iter().any(|f| *f == flag)
}

fn send_dialog_submits(
    mut commands: Commands,
    query: Query<(Entity, Option<&azalea::InConfigState>), With<azalea::local_player::WorldHolder>>,
) {
    let Some(shared) = SHARED.get() else {
        return;
    };
    let submits = dialog::take_submits(shared);
    if submits.is_empty() {
        return;
    }

    let Ok((entity, in_config)) = query.single() else {
        return;
    };
    let in_config = in_config.is_some();
    for submit in submits {
        match submit {
            dialog::Submit::RunCommand(command) if in_config => {
                log_warn!(
                    "dialog",
                    "commands are not supported in the configuration phase, \
                     so '{command}' was not sent"
                );
            }
            dialog::Submit::RunCommand(command) => {
                use azalea_protocol::packets::game::s_chat_command::ServerboundChatCommand;
                commands.trigger(azalea::packet::game::SendGamePacketEvent::new(
                    entity,
                    ServerboundChatCommand { command },
                ));
            }
            dialog::Submit::Custom { id, payload } => {
                let id = azalea_registry::identifier::Identifier::new(id);
                if in_config {
                    use azalea_protocol::packets::config::s_custom_click_action::ServerboundCustomClickAction;
                    commands.trigger(azalea::packet::config::SendConfigPacketEvent::new(
                        entity,
                        ServerboundCustomClickAction { id, payload },
                    ));
                } else {
                    use azalea_protocol::packets::game::s_custom_click_action::ServerboundCustomClickAction;
                    commands.trigger(azalea::packet::game::SendGamePacketEvent::new(
                        entity,
                        ServerboundCustomClickAction { id, payload },
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use azalea_registry::identifier::Identifier;

    use super::{has_feature, has_minecart_improvements};

    #[test]
    fn minecart_flag_is_found_with_or_without_namespace() {
        let vanilla = Identifier::new("minecraft:vanilla");
        assert!(!has_minecart_improvements(&[vanilla.clone()]));
        assert!(has_minecart_improvements(&[
            vanilla.clone(),
            Identifier::new("minecraft:minecart_improvements"),
        ]));
        assert!(has_minecart_improvements(&[Identifier::new(
            "minecart_improvements"
        )]));
        assert!(!has_minecart_improvements(&[Identifier::new(
            "other:minecart_improvements"
        )]));
        assert!(has_feature(&[vanilla], "minecraft:vanilla"));
        assert!(!has_feature(
            &[Identifier::new("minecart_improvements")],
            "minecraft:vanilla"
        ));
    }
}
