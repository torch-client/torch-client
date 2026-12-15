use std::sync::{Mutex, PoisonError};

use azalea::Client;
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::position::Vec3;
use azalea_inventory::ItemStack;
use azalea_inventory::components::EquipmentSlot;
use azalea_protocol::packets::game::ClientboundGamePacket;
use azalea_protocol::packets::game::c_add_entity::ClientboundAddEntity;
use azalea_protocol::packets::game::c_entity_position_sync::{
    ClientboundEntityPositionSync, PositionPath,
};
use azalea_protocol::packets::game::c_rotate_head::ClientboundRotateHead;
use azalea_protocol::packets::game::c_set_entity_data::ClientboundSetEntityData;
use azalea_protocol::packets::game::c_set_equipment::{ClientboundSetEquipment, EquipmentSlots};
use azalea_protocol::packets::game::c_swing_animation::ClientboundSwingAnimation;

const SLOTS: [EquipmentSlot; 6] = [
    EquipmentSlot::Mainhand,
    EquipmentSlot::Offhand,
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
];

struct Written {
    id: i32,
    pos: Vec3,
    y_rot: f32,
    x_rot: f32,
    on_ground: bool,
    equipment: [ItemStack; 6],
    flags: u8,
    pose: azalea::entity::Pose,
}

fn flags_and_pose(bot: &Client) -> (u8, azalea::entity::Pose) {
    use crate::client::tracking::flag;
    use azalea::entity::{Pose, metadata};
    let pose = bot.component::<Pose>().map(|p| *p).unwrap_or_default();
    let gliding = flag::<metadata::FallFlying>(bot);
    let bits = [
        (flag::<metadata::OnFire>(bot), 0x01),
        (pose == Pose::Crouching, 0x02),
        (flag::<metadata::Sprinting>(bot), 0x08),
        (flag::<metadata::Swimming>(bot), 0x10),
        (flag::<metadata::Invisible>(bot), 0x20),
        (flag::<metadata::CurrentlyGlowing>(bot), 0x40),
        (gliding, 0x80),
    ];
    let flags = bits
        .iter()
        .filter(|(on, _)| *on)
        .fold(0u8, |acc, (_, bit)| acc | bit);
    (flags, if gliding { Pose::FallFlying } else { pose })
}

fn write_data(id: MinecraftEntityId, flags: u8, pose: azalea::entity::Pose) {
    use azalea::entity::{EntityDataItem, EntityDataValue, EntityMetadataItems};
    write(ClientboundSetEntityData {
        id,
        packed_items: EntityMetadataItems(vec![
            EntityDataItem {
                index: 0,
                value: EntityDataValue::Byte(flags),
            },
            EntityDataItem {
                index: 6,
                value: EntityDataValue::Pose(pose),
            },
        ]),
    });
}

static WRITTEN: Mutex<Option<Written>> = Mutex::new(None);

fn written() -> std::sync::MutexGuard<'static, Option<Written>> {
    WRITTEN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn angle_byte(deg: f32) -> i8 {
    (deg * 256.0 / 360.0).floor() as i32 as i8
}

fn write(packet: impl azalea_protocol::packets::Packet<ClientboundGamePacket>) {
    let packet = packet.into_variant();
    match azalea_protocol::write::serialize_packet(&packet) {
        Ok(frame) => super::record::push_synthetic(&frame),
        Err(e) => crate::log_warn_once!(
            "replay",
            "could not encode a {} for the recording: {e}",
            packet_name(&packet)
        ),
    }
}

fn packet_name(p: &ClientboundGamePacket) -> &'static str {
    use azalea_protocol::packets::ProtocolPacket;
    p.name()
}

pub(crate) fn tick(bot: &Client) {
    if !super::record::recording() {
        if written().is_some() {
            *written() = None;
        }
        return;
    }
    let Ok(pos) = bot.position() else { return };
    let Ok(look) = bot.component::<azalea::entity::LookDirection>().map(|l| *l) else {
        return;
    };
    let on_ground = bot
        .component::<azalea::entity::Physics>()
        .map(|p| p.on_ground())
        .unwrap_or(true);
    let (y_rot, x_rot) = (look.y_rot(), look.x_rot());

    let mut slot = written();
    if let Some(id) = super::record::take_spawn() {
        let Some(uuid) = bot.profile().ok().map(|p| p.uuid) else {
            return;
        };
        write(ClientboundAddEntity {
            id: MinecraftEntityId(id),
            uuid,
            entity_type: azalea_registry::builtin::EntityKind::Player,
            modded_type: None,
            position: pos,
            movement: Vec3::ZERO.into(),
            x_rot: angle_byte(x_rot),
            y_rot: angle_byte(y_rot),
            y_head_rot: angle_byte(y_rot),
            data: 0,
        });
        *slot = Some(Written {
            id,
            pos,
            y_rot,
            x_rot,
            on_ground,
            equipment: std::array::from_fn(|_| ItemStack::Empty),
            flags: 0xFF,
            pose: azalea::entity::Pose::Standing,
        });
    }
    let Some(w) = slot.as_mut() else { return };
    let id = MinecraftEntityId(w.id);

    if w.pos != pos || w.y_rot != y_rot || w.x_rot != x_rot || w.on_ground != on_ground {
        write(ClientboundEntityPositionSync {
            id,
            position: PositionPath::Linear(pos),
            look_direction: look,
            on_ground,
        });
        if w.y_rot != y_rot {
            write(ClientboundRotateHead {
                entity_id: id,
                y_head_rot: angle_byte(y_rot),
            });
        }
        (w.pos, w.y_rot, w.x_rot, w.on_ground) = (pos, y_rot, x_rot, on_ground);
    }

    let (flags, pose) = flags_and_pose(bot);
    if w.flags != flags || w.pose != pose {
        write_data(id, flags, pose);
        (w.flags, w.pose) = (flags, pose);
    }

    if let Ok(inventory) = bot.component::<azalea::entity::inventory::Inventory>() {
        let mut changed = Vec::new();
        for (i, slot) in SLOTS.iter().enumerate() {
            let now = inventory.get_equipment(*slot).unwrap_or(&ItemStack::Empty);
            if *now != w.equipment[i] {
                w.equipment[i] = now.clone();
                changed.push((*slot, now.clone()));
            }
        }
        if !changed.is_empty() {
            write(ClientboundSetEquipment {
                entity_id: id,
                slots: EquipmentSlots { slots: changed },
            });
        }
    }
}

pub(crate) fn swing(off_hand: bool, animation: crate::entities::living::SwingAnimation) {
    if !super::record::recording() {
        return;
    }
    let Some(id) = written().as_ref().map(|w| w.id) else {
        return;
    };
    use crate::entities::living::SwingKind;
    use azalea_inventory::components::{SwingAnimation, SwingAnimationKind};
    use azalea_protocol::packets::game::s_interact::InteractionHand;
    write(ClientboundSwingAnimation {
        entity_id: MinecraftEntityId(id),
        hand: if off_hand {
            InteractionHand::OffHand
        } else {
            InteractionHand::MainHand
        },
        animation: SwingAnimation {
            kind: match animation.kind {
                SwingKind::None => SwingAnimationKind::None,
                SwingKind::Whack => SwingAnimationKind::Whack,
                SwingKind::Stab => SwingAnimationKind::Stab,
            },
            duration: animation.duration,
        },
    });
}
