use azalea::ecs::world::World as AzWorld;
use azalea::entity::metadata::{self, ArmorStandMarker, ShowArms, ShowBasePlate, Small};
use azalea::entity::{EntityUuid, LookDirection, Position};
use azalea_core::registry_holder::RegistryHolder;
use azalea_inventory::ItemStackData;
use azalea_registry::builtin::EntityKind;
use simdnbt::owned::{NbtCompound, NbtList, NbtTag};

#[derive(Clone)]
pub(super) struct Entity {
    pub key: u128,
    pub pos: [f64; 3],
    pub block_pos: Option<[i32; 3]>,
    pub tag: NbtCompound,
}

impl Entity {
    pub fn relative(&self, origin: [i32; 3]) -> NbtCompound {
        let mut tag = self.tag.clone();
        let pos = (0..3).map(|i| self.pos[i] - f64::from(origin[i])).collect();
        tag.insert("Pos", NbtTag::List(NbtList::Double(pos)));
        if let Some(b) = self.block_pos {
            tag.insert(
                "block_pos",
                NbtTag::IntArray((0..3).map(|i| b[i] - origin[i]).collect()),
            );
        }
        tag
    }
}

pub(super) struct Raw {
    pub column: (i32, i32),
    entity: Entity,
    item: Option<ItemStackData>,
    equipment: Vec<(&'static str, ItemStackData)>,
    painting: Option<u32>,
    facing: Option<u8>,
}

impl Raw {
    pub fn finish(self, registries: Option<&RegistryHolder>) -> Entity {
        use crate::play::item_components::stack_tag;
        let mut entity = self.entity;
        if let Some(item) = &self.item {
            entity
                .tag
                .insert("Item", NbtTag::Compound(stack_tag(item, registries)));
        }
        if !self.equipment.is_empty() {
            let mut slots = NbtCompound::new();
            for (name, stack) in &self.equipment {
                slots.insert(*name, NbtTag::Compound(stack_tag(stack, registries)));
            }
            entity.tag.insert("equipment", NbtTag::Compound(slots));
        }
        if let Some(id) = self.painting
            && let Some(registries) = registries
            && let Some(name) = {
                use azalea_registry::{DataRegistry, data::PaintingVariant};
                registries
                    .protocol_id_to_identifier(azalea::Identifier::from(PaintingVariant::NAME), id)
            }
        {
            entity
                .tag
                .insert("variant", NbtTag::String(name.to_string().as_str().into()));
            let drawn = crate::util::variants::painting_from_registry(registries, &name);
            if let (Some(v), Some(facing)) = (crate::util::variants::painting(&drawn), self.facing)
            {
                let half = |n: u32| if n % 2 == 0 { 0.5 } else { 0.0 };
                let left = match facing {
                    2 => [-1.0, 0.0, 0.0],
                    3 => [1.0, 0.0, 0.0],
                    4 => [0.0, 0.0, 1.0],
                    _ => [0.0, 0.0, -1.0],
                };
                for i in 0..3 {
                    entity.pos[i] += left[i] * half(v.width);
                }
                entity.pos[1] += half(v.height);
            }
        }
        entity
    }
}

const SLOT_NAMES: [&str; 8] = [
    "mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle",
];

pub(super) fn snapshot(bot: &azalea::Client) -> Vec<Raw> {
    let equipment = crate::client::tracking::equipment().lock().unwrap();
    let spawn_data = crate::client::tracking::add_entity_data().lock().unwrap();
    let mut out = Vec::new();
    super::super::nearby::each(bot, |seen| {
        if seen.kind == EntityKind::Player {
            return;
        }
        let w = seen.world;
        let Some(pos) = w.get::<Position>(seen.entity) else {
            return;
        };
        let pos = [pos.x, pos.y, pos.z];
        let flag = |on: bool| NbtTag::Byte(on as i8);
        let mut key = u128::from(seen.id as u32) | 1 << 127;
        let mut tag = NbtCompound::new();
        tag.insert("id", NbtTag::String(seen.kind.to_string().as_str().into()));
        let look = w
            .get::<LookDirection>(seen.entity)
            .copied()
            .unwrap_or_default();
        tag.insert(
            "Rotation",
            NbtTag::List(NbtList::Float(vec![look.y_rot(), look.x_rot()])),
        );
        tag.insert("Motion", NbtTag::List(NbtList::Double(vec![0.0; 3])));
        if let Some(uuid) = w.get::<EntityUuid>(seen.entity) {
            let n = uuid.as_u128();
            key = n;
            tag.insert(
                "UUID",
                NbtTag::IntArray((0..4).map(|i| (n >> (96 - 32 * i)) as u32 as i32).collect()),
            );
        }
        if let Some(name) = w
            .get::<metadata::CustomName>(seen.entity)
            .and_then(|n| n.0.as_deref())
        {
            tag.insert("CustomName", crate::play::item_components::text_tag(name));
        }
        if w.get::<metadata::CustomNameVisible>(seen.entity)
            .is_some_and(|v| v.0)
        {
            tag.insert("CustomNameVisible", flag(true));
        }
        if w.get::<metadata::NoGravity>(seen.entity)
            .is_some_and(|v| v.0)
        {
            tag.insert("NoGravity", flag(true));
        }
        if w.get::<metadata::Silent>(seen.entity).is_some_and(|v| v.0) {
            tag.insert("Silent", flag(true));
        }
        let invisible = w
            .get::<metadata::Invisible>(seen.entity)
            .is_some_and(|v| v.0);
        let spawned = spawn_data.get(&seen.id).copied();
        let (mut block_pos, mut item, mut worn, mut painting, mut painting_facing) =
            (None, None, Vec::new(), None, None);
        let mut pos = pos;
        let mut hang = |facing: u8| {
            let b = block_of(pos);
            let n = NORMALS[facing as usize];
            pos = [0, 1, 2].map(|i| f64::from(b[i]) + 0.5 - n[i] * 0.46875);
            block_pos = Some(b);
        };

        match seen.kind {
            EntityKind::ItemFrame | EntityKind::GlowItemFrame => {
                item = w
                    .get::<metadata::ItemFrameItem>(seen.entity)
                    .and_then(|i| i.0.as_present().cloned());
                let rotation = w.get::<metadata::Rotation>(seen.entity).map_or(0, |r| r.0);
                tag.insert("ItemRotation", NbtTag::Byte(rotation as i8));
                tag.insert("ItemDropChance", NbtTag::Float(1.0));
                let south = azalea_core::direction::Direction::South as u8;
                let facing = match w
                    .get::<metadata::ItemFrameDirection>(seen.entity)
                    .map(|d| d.0 as u8)
                {
                    Some(d) if d != south => d,
                    _ => spawned_3d(spawned),
                };
                tag.insert("Facing", NbtTag::Byte(facing as i8));
                tag.insert("Invisible", flag(invisible));
                tag.insert("Fixed", flag(false));
                hang(facing);
            }
            EntityKind::Painting => {
                let facing3 = spawned_3d(spawned);
                let facing = match facing3 {
                    4 => 1,
                    2 => 2,
                    5 => 3,
                    _ => 0,
                };
                tag.insert("facing", NbtTag::Byte(facing));
                painting = painting_variant(w, seen.entity);
                painting_facing = Some(facing3);
                hang(facing3);
            }
            EntityKind::ArmorStand => {
                tag.insert("Invisible", flag(invisible));
                tag.insert(
                    "Small",
                    flag(w.get::<Small>(seen.entity).is_some_and(|v| v.0)),
                );
                tag.insert(
                    "ShowArms",
                    flag(w.get::<ShowArms>(seen.entity).is_some_and(|v| v.0)),
                );
                tag.insert("DisabledSlots", NbtTag::Int(0));
                tag.insert(
                    "NoBasePlate",
                    flag(w.get::<ShowBasePlate>(seen.entity).is_some_and(|v| !v.0)),
                );
                if w.get::<ArmorStandMarker>(seen.entity).is_some_and(|v| v.0) {
                    tag.insert("Marker", flag(true));
                }
                tag.insert("Pose", NbtTag::Compound(pose(w, seen.entity)));
                if let Some(e) = equipment.get(&seen.id) {
                    for (name, stack) in SLOT_NAMES.iter().zip(&e.stacks) {
                        if let Some(data) = stack.as_present() {
                            worn.push((*name, data.clone()));
                        }
                    }
                }
            }
            _ => {}
        }
        let column = ((pos[0].floor() as i32) >> 4, (pos[2].floor() as i32) >> 4);
        out.push(Raw {
            column,
            entity: Entity {
                key,
                pos,
                block_pos,
                tag,
            },
            item,
            equipment: worn,
            painting,
            facing: painting_facing,
        });
    });
    out
}

const NORMALS: [[f64; 3]; 6] = [
    [0.0, -1.0, 0.0],
    [0.0, 1.0, 0.0],
    [0.0, 0.0, -1.0],
    [0.0, 0.0, 1.0],
    [-1.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
];

fn spawned_3d(data: Option<i32>) -> u8 {
    data.and_then(|d| u8::try_from(d).ok())
        .filter(|&d| d < 6)
        .unwrap_or(3)
}

fn block_of(pos: [f64; 3]) -> [i32; 3] {
    pos.map(|v| v.floor() as i32)
}

fn pose(w: &AzWorld, e: azalea::ecs::entity::Entity) -> NbtCompound {
    let mut out = NbtCompound::new();
    let mut put = |name: &str, r: Option<&azalea::entity::Rotations>| {
        if let Some(r) = r {
            out.insert(name, NbtTag::List(NbtList::Float(vec![r.x, r.y, r.z])));
        }
    };
    put("Head", w.get::<metadata::HeadPose>(e).map(|p| &p.0));
    put("Body", w.get::<metadata::BodyPose>(e).map(|p| &p.0));
    put("LeftArm", w.get::<metadata::LeftArmPose>(e).map(|p| &p.0));
    put("RightArm", w.get::<metadata::RightArmPose>(e).map(|p| &p.0));
    put("LeftLeg", w.get::<metadata::LeftLegPose>(e).map(|p| &p.0));
    put("RightLeg", w.get::<metadata::RightLegPose>(e).map(|p| &p.0));
    out
}

fn painting_variant(w: &AzWorld, e: azalea::ecs::entity::Entity) -> Option<u32> {
    use azalea_registry::{DataRegistry, Holder};
    match &w.get::<metadata::PaintingVariant>(e)?.0 {
        Holder::Reference(v) => Some(v.protocol_id()),
        Holder::Direct(_) => None,
    }
}
