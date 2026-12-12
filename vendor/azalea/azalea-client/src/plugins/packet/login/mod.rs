mod events;

use std::sync::atomic::Ordering;

use azalea_protocol::packets::{
    ConnectionProtocol, RSA_LOGIN,
    login::{
        ClientboundApplyOptions, ClientboundCookieRequest, ClientboundCustomQuery, ClientboundKey,
        ClientboundLoginDisconnect, ClientboundLoginFinished, ClientboundLoginPacket,
        ClientboundSetupCompression, ServerboundLoginAcknowledged, ServerboundOptionsApplied,
    },
};
use bevy_ecs::prelude::*;
pub use events::*;
use tracing::{debug, error};

use super::as_system;
use crate::{
    InConfigState, account::Account, connection::RawConnection, cookies::RequestCookieEvent,
    disconnect::DisconnectEvent, packet::declare_packet_handlers, player::GameProfileComponent,
};

pub fn process_packet(ecs: &mut World, player: Entity, packet: &ClientboundLoginPacket) {
    let mut handler = LoginPacketHandler { player, ecs };

    declare_packet_handlers!(
        ClientboundLoginPacket,
        packet,
        handler,
        [
            key,
            login_disconnect,
            login_finished,
            setup_compression,
            custom_query,
            cookie_request,
            apply_options
        ]
    );
}

#[derive(Clone, Component, Debug)]
pub struct InLoginState;

pub struct LoginPacketHandler<'a> {
    pub ecs: &'a mut World,
    pub player: Entity,
}
impl LoginPacketHandler<'_> {
    pub fn key(&mut self, p: &ClientboundKey) {
        debug!("Got key exchange request {p:?}");

        as_system::<(Commands, Query<&Account>)>(self.ecs, |(mut commands, query)| {
            let Ok(account) = query.get(self.player) else {
                error!(
                    "Expected Account component to be present on player when receiving key packet."
                );
                return;
            };
            commands.trigger(ReceiveKeyEvent {
                entity: self.player,
                account: account.clone(),
                packet: p.clone(),
            });
        });
    }
    pub fn login_disconnect(&mut self, p: &ClientboundLoginDisconnect) {
        debug!("Got disconnect {:?}", p);

        as_system::<MessageWriter<_>>(self.ecs, |mut events| {
            events.write(DisconnectEvent {
                entity: self.player,
                reason: Some(p.reason.clone()),
            });
        });
    }
    pub fn login_finished(&mut self, p: &ClientboundLoginFinished) {
        debug!(
            "Got profile {:?}. login is finished and we're now switching to the config state",
            p.game_profile
        );

        as_system::<(Commands, Query<&mut RawConnection>)>(
            self.ecs,
            |(mut commands, mut query)| {
                let mut conn = query
                    .get_mut(self.player)
                    .expect("RawConnection component should be present when receiving packets");
                // The acknowledgement must go out before compression is
                // enabled, and `Commands::trigger` is deferred, so write it
                // directly instead of through SendLoginPacketEvent.
                if let Err(e) = conn.write(ServerboundLoginAcknowledged) {
                    error!("Error sending login acknowledged packet: {e:?}");
                }
                if let Some(net_conn) = conn.net_conn() {
                    net_conn.apply_connection_options(p.options);
                }

                commands
                    .entity(self.player)
                    .remove::<InLoginState>()
                    .insert(InConfigState)
                    .insert(GameProfileComponent(p.game_profile.clone()));

                conn.state = ConnectionProtocol::Configuration;
            },
        );
    }
    pub fn setup_compression(&mut self, p: &ClientboundSetupCompression) {
        debug!("Got compression request {p:?}");

        as_system::<Query<&mut RawConnection>>(self.ecs, |mut query| {
            let mut conn = query
                .get_mut(self.player)
                .expect("RawConnection component should be present when receiving packets");
            if let Some(net_conn) = &mut conn.net_conn() {
                if RSA_LOGIN.load(Ordering::Relaxed) {
                    // Pre-26.4 servers turn compression on immediately.
                    net_conn.set_compression_threshold(Some(p.compression_threshold as u32));
                } else {
                    net_conn.set_pending_compression(Some(p.compression_threshold as u32));
                }
            }
        })
    }
    pub fn apply_options(&mut self, p: &ClientboundApplyOptions) {
        debug!("Got connection options {p:?}");

        as_system::<(Commands, Query<&mut RawConnection>)>(
            self.ecs,
            |(commands, mut query)| {
                let _ = &commands;
                let mut conn = query
                    .get_mut(self.player)
                    .expect("RawConnection component should be present when receiving packets");
                // The acknowledgement itself is not encrypted, and
                // `Commands::trigger` is deferred, so write it directly
                // before enabling encryption/compression.
                if let Err(e) = conn.write(ServerboundOptionsApplied) {
                    error!("Error sending options applied packet: {e:?}");
                }
                if let Some(net_conn) = conn.net_conn() {
                    net_conn.apply_connection_options(p.options.options);
                }
            },
        );
    }
    pub fn custom_query(&mut self, p: &ClientboundCustomQuery) {
        debug!("Got custom query {p:?}");

        as_system::<MessageWriter<ReceiveCustomQueryEvent>>(self.ecs, |mut events| {
            events.write(ReceiveCustomQueryEvent {
                entity: self.player,
                packet: p.clone(),
                disabled: false,
            });
        });
    }
    pub fn cookie_request(&mut self, p: &ClientboundCookieRequest) {
        debug!("Got cookie request packet {p:?}");
        as_system::<Commands>(self.ecs, |mut commands| {
            commands.trigger(RequestCookieEvent {
                entity: self.player,
                key: p.key.clone(),
            });
        });
    }
}
