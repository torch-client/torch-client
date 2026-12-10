use std::sync::Mutex;

use azalea::Client;
use azalea::app::{App, Plugin};
use azalea::ecs::prelude::*;
use azalea::packet::game::SendGamePacketEvent;
use azalea::physics::PhysicsSystems;
use azalea_core::tick::GameTick;
use azalea_protocol::packets::Packet;
use azalea_protocol::packets::game::ServerboundGamePacket;

enum Outgoing {
    Packet(ServerboundGamePacket),
    #[cfg_attr(not(feature = "multiversion"), allow(dead_code))]
    Frame(Box<[u8]>),
}

static QUEUE: Mutex<Vec<(Entity, Outgoing)>> = Mutex::new(Vec::new());

pub(crate) fn send(bot: &Client, packet: impl Packet<ServerboundGamePacket>) {
    send_from(bot.entity, packet);
}

pub(crate) fn send_from(entity: Entity, packet: impl Packet<ServerboundGamePacket>) {
    QUEUE
        .lock()
        .unwrap()
        .push((entity, Outgoing::Packet(packet.into_variant())));
}

pub(crate) fn send_legacy_swing(bot: &Client, off_hand: bool) {
    #[cfg(feature = "multiversion")]
    if let Some(frame) = crate::protocol::hop::legacy_swing(off_hand) {
        QUEUE
            .lock()
            .unwrap()
            .push((bot.entity, Outgoing::Frame(frame)));
    }
    #[cfg(not(feature = "multiversion"))]
    let _ = (bot, off_hand);
}

static AFTER_ATTACK: Mutex<Vec<(Entity, ServerboundGamePacket)>> = Mutex::new(Vec::new());

pub(crate) fn send_after_attack(bot: &Client, packet: impl Packet<ServerboundGamePacket>) {
    AFTER_ATTACK
        .lock()
        .unwrap()
        .push((bot.entity, packet.into_variant()));
}

fn flush(world: &mut World) {
    let queued = std::mem::take(&mut *QUEUE.lock().unwrap());
    for (sent_by, outgoing) in queued {
        match outgoing {
            Outgoing::Packet(packet) => world.trigger(SendGamePacketEvent { sent_by, packet }),
            Outgoing::Frame(frame) => {
                if let Some(mut conn) = world.get_mut::<azalea::connection::RawConnection>(sent_by)
                    && let Some(net) = conn.net_conn()
                {
                    azalea_protocol::packet_trace::note_sent(
                        azalea_protocol::packets::ConnectionProtocol::Game,
                        "swing",
                        &frame,
                    );
                    let _ = net.write_raw(&frame);
                }
            }
        }
    }
}

fn flush_after_attack(world: &mut World) {
    let queued = std::mem::take(&mut *AFTER_ATTACK.lock().unwrap());
    for (sent_by, packet) in queued {
        world.trigger(SendGamePacketEvent { sent_by, packet });
    }
}

pub(crate) struct OutboxPlugin;

impl Plugin for OutboxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            GameTick,
            flush
                .before(azalea::inventory::ensure_has_sent_carried_item)
                .before(azalea::mining::handle_mining_queued)
                .before(azalea::interact::handle_start_use_item_queued)
                .before(azalea::attack::handle_attack_queued)
                .before(PhysicsSystems),
        )
        .add_systems(
            GameTick,
            flush_after_attack
                .after(azalea::attack::handle_attack_queued)
                .before(PhysicsSystems),
        );
    }
}
