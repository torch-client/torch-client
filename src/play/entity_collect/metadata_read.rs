use azalea::entity::{LookDirection, dimensions::EntityDimensions, metadata};
use azalea_registry::builtin::EntityKind;
use entities::Pose;
use entities::animation::{TickInput, walk_factor};
use entities::state::ExtrasShared;

use super::*;

pub(super) struct MetaCtx<'a> {
    pub(super) heads: &'a HashMap<i32, f32>,
    pub(super) equip: &'a HashMap<i32, crate::client::tracking::Equipment>,
    pub(super) meta18: &'a HashMap<i32, u8>,
    pub(super) grounded: &'a HashMap<i32, bool>,
    pub(super) add_entity_data_map: &'a HashMap<i32, i32>,
    pub(super) velocity_map: &'a HashMap<i32, ([f64; 3], u64)>,
    pub(super) attributes_map: &'a HashMap<i32, EntityAttributes>,
    pub(super) riders: &'a HashSet<i32>,
    pub(super) vehicles: &'a HashSet<i32>,
    pub(super) leash_map: Option<&'a HashMap<i32, i32>>,
    pub(super) cache: &'a HashMap<i32, MetaCache>,
    pub(super) dirty: &'a HashMap<i32, u8>,
    pub(super) now: i64,
    pub(super) view_scale: f64,
}

pub(super) fn read(
    ctx: &MetaCtx,
    eref: &EntityView,
    id: i32,
    kind: EntityKind,
    pos: AzVec3,
) -> Pending {
    let (y_rot, x_rot) = eref
        .get_component::<LookDirection>()
        .map(|l| (l.y_rot(), l.x_rot()))
        .unwrap_or((0.0, 0.0));
    match ctx
        .cache
        .get(&id)
        .filter(|c| c.kind == kind && !ctx.dirty.contains_key(&id))
    {
        Some(cached) => patch_cached(ctx, eref, cached, id, kind, pos, (y_rot, x_rot)),
        None => read_full(ctx, eref, id, kind, pos, (y_rot, x_rot)),
    }
}

fn patch_cached(
    ctx: &MetaCtx,
    eref: &EntityView,
    c: &MetaCache,
    id: i32,
    kind: EntityKind,
    pos: AzVec3,
    (y_rot, x_rot): (f32, f32),
) -> Pending {
    let &MetaCtx {
        heads,
        grounded,
        velocity_map,
        riders,
        leash_map,
        ..
    } = ctx;
    let mut input = c.input.clone();
    let mut refiled = false;
    if let Some(framed) = c.framed_map {
        let (map, markers) = frame_map(framed);
        let same_markers = match (&input.shared.map_markers, &markers) {
            (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if input.shared.item.map_id != map || !same_markers {
            let shared = input.shared_mut();
            shared.item.map_id = map;
            shared.map_markers = markers;
            refiled = true;
        }
    }
    let mut skin_wait = c.skin_wait;
    if skin_wait.is_some_and(|seen| seen != mannequin_skin::generation())
        && let Some(profile) = eref.get_component::<metadata::Profile>()
        && let Some(worn) = input.shared.avatar.as_deref().copied()
    {
        let (skin, wait) = mannequin_skin::resolve(profile, Some(worn.skin));
        skin_wait = wait;
        if skin != worn.skin {
            input.shared_mut().avatar = Some(Box::new(Avatar { skin, ..worn }));
        }
        refiled = true;
    }
    input.simulate = true;
    input.pos = hanging_position(kind, [pos.x, pos.y, pos.z], input.shared.hanging_direction);
    input.y_rot = y_rot;
    input.x_rot = x_rot;
    input.head_rot = heads.get(&id).copied();
    input.velocity = velocity_map.get(&id).copied();
    input.on_ground = grounded.get(&id).copied().unwrap_or(false);
    input.is_passenger = riders.contains(&id);
    input.walk_halted = matches!(kind, EntityKind::Camel | EntityKind::CamelHusk)
        && (input.pose != Pose::Standing || input.shared.dash);
    input.head_targets = [None; 2];
    input.attach = None;
    input.attack_target = None;
    input.leash_holder = leash_map.and_then(|m| m.get(&id).copied());
    let (animal, camel_pose, glow) = seat_and_glow(eref, kind, input.is_passenger);
    input.outline = glow.outline();
    input.camel_pose = camel_pose;
    let deferred = EntityDeferred {
        variant: c.variant,
        head_target_ids: c.head_target_ids,
        sleeping_pos: c.sleeping_pos,
        block_pos: AzBlockPos::from(pos),
        eye_pos: AzBlockPos::from(pos.up(input.eye_height as f64)),
    };
    Pending {
        id,
        kind,
        input,
        deferred,
        fresh: refiled,
        animal,
        camel_pose,
        glow,
        framed_map: c.framed_map,
        skin_wait,
    }
}

#[inline(never)]
fn read_full(
    ctx: &MetaCtx,
    eref: &EntityView,
    id: i32,
    kind: EntityKind,
    pos: AzVec3,
    (y_rot, x_rot): (f32, f32),
) -> Pending {
    let &MetaCtx {
        heads,
        equip,
        meta18,
        grounded,
        add_entity_data_map,
        velocity_map,
        attributes_map,
        riders,
        vehicles,
        leash_map,
        cache,
        now,
        view_scale,
        ..
    } = ctx;
    let living = is_living(kind);
    let pose = eref
        .get_component::<azalea::entity::Pose>()
        .map(|p| entity_pose(*p))
        .unwrap_or_default();
    let worn = equip.get(&id).cloned().unwrap_or_default();

    let mut eating = false;
    let health = if living {
        meta::<metadata::Health>(eref).unwrap_or(1.0)
    } else {
        1.0
    };
    let attributes = EntityAttributes::of(attributes_map, id);
    let max_health = |default: f32| {
        attributes
            .value(azalea_registry::builtin::Attribute::MaxHealth)
            .map_or(default, |v| v as f32)
    };
    let mut shared = ExtrasShared::default();

    if living {
        shared.is_baby = flag::<metadata::AbstractAgeableBaby>(eref)
            || flag::<metadata::ZombieBaby>(eref)
            || flag::<metadata::ZoglinBaby>(eref)
            || flag::<metadata::PiglinBaby>(eref);

        shared.powered = if kind == EntityKind::Wither {
            health <= max_health(300.0) / 2.0
        } else {
            flag::<metadata::IsPowered>(eref)
        };

        shared.size = meta::<metadata::AbstractCubeMobSize>(eref)
            .or_else(|| meta::<metadata::PhantomSize>(eref))
            .unwrap_or(1);

        shared.sheared =
            flag::<metadata::SheepSheared>(eref) || flag::<metadata::BoggedSheared>(eref);
        if kind == EntityKind::Sheep {
            shared.wool_color = meta18
                .get(&id)
                .copied()
                .map(entities::animation::sheep_wool_color)
                .unwrap_or(0);
        }

        shared.tame = flag::<metadata::Tame>(eref) || flag::<metadata::Tamed>(eref);
        shared.sitting = flag::<metadata::InSittingPose>(eref)
            || flag::<metadata::FoxSitting>(eref)
            || flag::<metadata::PandaSitting>(eref);
        shared.collar_color = meta::<metadata::WolfCollarColor>(eref)
            .or_else(|| meta::<metadata::CatCollarColor>(eref))
            .map(|c| c as u8)
            .unwrap_or(14);

        shared.variant_id = meta::<metadata::HorseTypeVariant>(eref)
            .or_else(|| meta::<metadata::LlamaVariant>(eref))
            .or_else(|| meta::<metadata::TropicalFishTypeVariant>(eref))
            .or_else(|| meta::<metadata::RabbitKind>(eref))
            .or_else(|| meta::<metadata::FoxKind>(eref))
            .or_else(|| meta::<metadata::MooshroomKind>(eref))
            .or_else(|| meta::<metadata::AxolotlVariant>(eref))
            .or_else(|| meta::<metadata::SalmonKind>(eref))
            .or_else(|| meta::<metadata::ParrotVariant>(eref))
            .unwrap_or(0);
        if kind == EntityKind::Panda {
            let main = meta::<metadata::MainGene>(eref).unwrap_or(0);
            let hidden = meta::<metadata::HiddenGene>(eref).unwrap_or(0);
            shared.variant_id = panda_variant(main, hidden);
            shared.scared =
                shared.variant_id == 2 && crate::renderer::environment::thunder_level() > 0.9;
        }

        shared.attach_face = meta::<metadata::AttachFace>(eref)
            .map(entities::Direction::from)
            .unwrap_or(entities::Direction::Down);
        shared.color = meta::<metadata::ShulkerColor>(eref).unwrap_or(16);
    }
    let peek_target = if living {
        f32::from(meta::<metadata::Peek>(eref).unwrap_or(0) as i8) * 0.01
    } else {
        0.0
    };

    let open_mouth = living
        && eref
            .get_component::<metadata::AbstractHorseStanding>()
            .is_some()
        && meta18
            .get(&id)
            .copied()
            .is_some_and(entities::animation::horse_open_mouth);

    let lying = living && flag::<metadata::IsLying>(eref);
    let relax_state_one = living && flag::<metadata::RelaxStateOne>(eref);

    if !is_bare_object(kind) {
        let dropped = meta::<metadata::ItemItem>(eref);
        (shared.item_label, shared.item_count) = match (&dropped, kind) {
            (Some(stack), azalea_registry::builtin::EntityKind::Item) => item_label(stack),
            _ => (std::sync::Arc::default(), 0),
        };
        shared.item = dropped
            .or_else(|| meta::<metadata::ItemFrameItem>(eref))
            .or_else(|| meta::<metadata::ItemDisplayItemStack>(eref))
            .or_else(|| meta::<metadata::FireworksItem>(eref))
            .or_else(|| meta::<metadata::AbstractThrownItemProjectileItemStack>(eref))
            .or_else(|| meta::<metadata::EyeOfEnderItemStack>(eref))
            .or_else(|| meta::<metadata::FireballItemStack>(eref))
            .or_else(|| meta::<metadata::SmallFireballItemStack>(eref))
            .or_else(|| meta::<metadata::OminousItemSpawnerItem>(eref))
            .map(|stack| held_item(&stack))
            .unwrap_or_default();
        shared.item_rotation = meta::<metadata::Rotation>(eref).unwrap_or(0);
    }

    let spawn_data = add_entity_data_map.get(&id).copied();
    let spawned_direction = || {
        spawn_data
            .and_then(|data| u8::try_from(data).ok())
            .filter(|&data| data < 6)
            .map(entities::Direction::from_index)
            .unwrap_or(entities::Direction::South)
    };
    match kind {
        EntityKind::ItemFrame | EntityKind::GlowItemFrame => {
            shared.hanging_direction =
                match meta::<metadata::ItemFrameDirection>(eref).map(entities::Direction::from) {
                    Some(dir) if dir != entities::Direction::South => dir,
                    _ => spawned_direction(),
                };
        }
        EntityKind::Painting => shared.hanging_direction = spawned_direction(),
        EntityKind::FishingBobber => shared.hook_owner = spawn_data,
        EntityKind::ExperienceOrb => {
            shared.xp_value = meta::<metadata::Value>(eref).unwrap_or(0);
        }
        EntityKind::Cushion => {
            shared.color = meta::<metadata::CushionColor>(eref).map_or(0, |c| c as u8);
        }
        _ => {}
    }

    let framed_map = if is_item_frame(kind) {
        shared.item.map_id
    } else {
        None
    };
    if let Some(map) = shared.item.map_id
        && !has_map(map)
    {
        shared.item.map_id = None;
    }
    if let Some(framed) = framed_map {
        shared.map_markers = frame_map(framed).1;
    }

    if living {
        if let Some(data) = meta::<metadata::VillagerVillagerData>(eref)
            .or_else(|| meta::<metadata::ZombieVillagerVillagerData>(eref))
        {
            shared.villager_kind = Some(data.kind.to_str());
            shared.villager_profession = Some(data.profession.to_str());
            shared.villager_level = data.level;
        }

        shared.interested =
            flag::<metadata::WolfInterested>(eref) || flag::<metadata::FoxInterested>(eref);
        shared.anger_ticks = meta::<metadata::WolfAngerEndTime>(eref)
            .or_else(|| meta::<metadata::BeeAngerEndTime>(eref))
            .filter(|end| *end > 0)
            .map(|end| (end - now).clamp(0, i32::MAX as i64) as i32)
            .unwrap_or(0);
    }

    if living {
        shared.crouching = pose == Pose::Crouching || flag::<metadata::FoxCrouching>(eref);
        shared.sleeping = flag::<metadata::Sleeping>(eref);
        shared.pouncing = flag::<metadata::Pouncing>(eref);
        shared.faceplanted = flag::<metadata::Faceplanted>(eref);

        shared.on_back = flag::<metadata::OnBack>(eref);
        shared.panda_rolling = flag::<metadata::PandaRolling>(eref);
        shared.bee_rolling = flag::<metadata::BeeRolling>(eref);
        shared.unhappy_counter = meta::<metadata::PandaUnhappyCounter>(eref)
            .or_else(|| meta::<metadata::AbstractVillagerUnhappyCounter>(eref))
            .unwrap_or(0);

        shared.left_horn = meta::<metadata::HasLeftHorn>(eref).unwrap_or(true);
        shared.right_horn = meta::<metadata::HasRightHorn>(eref).unwrap_or(true);

        shared.standing = flag::<metadata::PolarBearStanding>(eref);
        shared.anger_level = meta::<metadata::ClientAngerLevel>(eref).unwrap_or(0);

        shared.has_pumpkin = meta::<metadata::HasPumpkin>(eref).unwrap_or(true);

        shared.charged = if kind == EntityKind::Ghast {
            flag::<metadata::IsCharging>(eref)
        } else {
            flag::<metadata::Charged>(eref)
        };
        shared.moving = flag::<metadata::Moving>(eref);
        shared.attack_target = meta::<metadata::AttackTarget>(eref).unwrap_or(0);

        shared.resting = flag::<metadata::Resting>(eref);
        shared.dancing = flag::<metadata::Dancing>(eref) || flag::<metadata::IsDancing>(eref);
    }

    shared.saddled = worn.saddle.is_some();
    let ridden = vehicles.contains(&id);
    shared.ridden = ridden;
    shared.passenger = riders.contains(&id);
    if living {
        shared.has_chest = flag::<metadata::Chest>(eref);
        eating = flag::<metadata::Eating>(eref)
            || meta::<metadata::EatCounter>(eref).is_some_and(|c| c > 0);
        shared.rearing = flag::<metadata::AbstractHorseStanding>(eref);
        shared.dash =
            flag::<metadata::CamelDash>(eref) || flag::<metadata::AbstractNautilusDash>(eref);

        shared.sniffer_state = meta::<metadata::SnifferState>(eref)
            .map(|s| {
                use azalea::entity::SnifferStateKind as S;
                match s {
                    S::Idling => 0,
                    S::FeelingHappy => 1,
                    S::Scenting => 2,
                    S::Sniffing => 3,
                    S::Searching => 4,
                    S::Digging => 5,
                    S::Rising => 6,
                }
            })
            .unwrap_or(0);
        shared.armadillo_state = meta::<metadata::ArmadilloState>(eref)
            .map(|s| {
                use azalea::entity::ArmadilloStateKind as S;
                match s {
                    S::Idle => 0,
                    S::Rolling => 1,
                    S::Scared => 2,
                    S::Unrolling => 3,
                }
            })
            .unwrap_or(0);
        shared.copper_golem_state = meta::<metadata::CopperGolemState>(eref)
            .map(|s| {
                use azalea::entity::CopperGolemStateKind as S;
                match s {
                    S::Idle => 0,
                    S::GettingItem => 1,
                    S::GettingNoItem => 2,
                    S::DroppingItem => 3,
                    S::DroppingNoItem => 4,
                }
            })
            .unwrap_or(0);
        shared.weather_state = meta::<metadata::WeatherState>(eref)
            .map(|s| {
                use azalea::entity::WeatheringCopperStateKind as S;
                match s {
                    S::Unaffected => 0,
                    S::Exposed => 1,
                    S::Weathered => 2,
                    S::Oxidized => 3,
                }
            })
            .unwrap_or(0);
        shared.has_egg = flag::<metadata::HasEgg>(eref);
        shared.laying_egg = flag::<metadata::LayingEgg>(eref);
        shared.tearing_down = flag::<metadata::IsTearingDown>(eref);
        shared.active = flag::<metadata::IsActive>(eref);

        shared.puff_state = meta::<metadata::PuffState>(eref).unwrap_or(0);

        shared.carried_block = meta::<metadata::CarryState>(eref).and_then(block_state_id);
        shared.creepy = flag::<metadata::Creepy>(eref);

        shared.spell = meta::<metadata::SpellCasting>(eref).unwrap_or(0);
        shared.charging_crossbow = flag::<metadata::PillagerIsChargingCrossbow>(eref)
            || flag::<metadata::PiglinIsChargingCrossbow>(eref);
        shared.celebrating = flag::<metadata::IsCelebrating>(eref);

        shared.dragon_phase = meta::<metadata::Phase>(eref).unwrap_or(0);
    }

    let (paddling_left, paddling_right) = if instance_of::<metadata::AbstractVehicle>(eref) {
        read_vehicle(eref, kind, &mut shared)
    } else {
        (false, false)
    };

    shared.block_state = meta::<metadata::TntBlockState>(eref)
        .and_then(block_state_id)
        .or_else(|| {
            (kind == EntityKind::FallingBlock)
                .then(|| add_entity_data_map.get(&id).copied())
                .flatten()
                .and_then(|data| azalea::block::BlockState::try_from(data).ok())
                .and_then(block_state_id)
        })
        .or_else(|| {
            (kind == EntityKind::SulfurCube)
                .then_some(worn.body_block)
                .flatten()
        })
        .or_else(|| {
            (kind == EntityKind::CopperGolem)
                .then_some(worn.saddle_block)
                .flatten()
        });
    shared.fuse = meta::<metadata::Fuse>(eref).unwrap_or(0);

    if instance_of::<metadata::AbstractArrow>(eref) {
        shared.in_ground = flag::<metadata::InGround>(eref);
        shared.arrow_tipped = meta::<metadata::EffectColor>(eref).is_some_and(|c| c > 0);
    }

    if instance_of::<metadata::ArmorStand>(eref) {
        read_armor_stand(eref, &mut shared);
    }

    shared.main_hand = worn.main_hand;
    shared.off_hand = worn.off_hand;
    shared.head = worn.head;
    shared.armor_look = worn.armor_look;
    shared.armor_foil = worn.armor_foil;
    shared.armor_trim = worn.armor_trim;
    shared.body_armor = worn.body_armor;
    shared.body_look = worn.body_look;
    let mut skin_wait = None;
    if kind == EntityKind::Mannequin {
        let worn = cache
            .get(&id)
            .filter(|c| c.kind == kind)
            .and_then(|c| c.input.shared.avatar.as_deref())
            .map(|avatar| avatar.skin);
        let mut avatar = Avatar {
            skin: worn.unwrap_or(AvatarSkin::DEFAULT),
            parts: meta::<metadata::PlayerModeCustomisation>(eref).unwrap_or(Avatar::ALL_PARTS),
            arrows: meta::<metadata::ArrowCount>(eref).unwrap_or(0).max(0) as u32,
            stingers: meta::<metadata::StingerCount>(eref).unwrap_or(0).max(0) as u32,
        };
        if let Some(profile) = eref.get_component::<metadata::Profile>() {
            (avatar.skin, skin_wait) = mannequin_skin::resolve(profile, worn);
        }
        shared.avatar = Some(Box::new(avatar));
        shared.left_handed = meta::<metadata::PlayerMainHand>(eref)
            .is_some_and(|arm| matches!(arm, azalea::entity::HumanoidArm::Left));
    } else if living {
        shared.left_handed = flag::<metadata::LeftHanded>(eref);
    }
    if kind == EntityKind::SulfurCube
        && let Some(id) = shared.body_armor.filter(|id| entities::is_skull(id))
    {
        shared.head = crate::renderer::anim::HeldItem {
            id,
            count: 1,
            ..Default::default()
        };
        shared.block_state = None;
    }
    if matches!(kind, EntityKind::Piglin | EntityKind::PiglinBrute) {
        shared.holding_tool = is_tool(shared.main_hand.id);
    }

    let custom_name = meta::<metadata::CustomName>(eref).flatten();
    shared.name_spans = custom_name
        .as_ref()
        .map(|text| crate::client::chat_text::to_spans(text).into())
        .unwrap_or_default();
    shared.name = custom_name.map(|text| text.to_string());
    shared.name_visible = flag::<metadata::CustomNameVisible>(eref);

    shared.sprinting = flag::<metadata::Sprinting>(eref);
    if living {
        shared.sneezing = flag::<metadata::Sneezing>(eref);
        shared.sneeze_time = meta::<metadata::SneezeCounter>(eref).unwrap_or(0);
        shared.suffocating = flag::<metadata::Suffocating>(eref);
        shared.can_move = meta::<metadata::CanMove>(eref).unwrap_or(true);
    }

    if matches!(kind, EntityKind::Wolf) {
        shared.tail_angle = if shared.anger_ticks > 0 {
            1.539_380_4
        } else if shared.tame {
            let max = max_health(40.0);
            let damaged = (max - health) / max;
            (0.55 - damaged * 0.4) * std::f32::consts::PI
        } else {
            0.628_318_55
        };
    }

    if living {
        shared.has_stinger = !flag::<metadata::HasStung>(eref);
        shared.has_nectar = flag::<metadata::HasNectar>(eref);
    }

    shared.fall_flying = flag::<metadata::FallFlying>(eref);
    if living {
        shared.using_item = flag::<metadata::AbstractLivingUsingItem>(eref);
        shared.use_offhand = flag::<metadata::AbstractLivingUsingOffhand>(eref);
        let use_item = match (shared.using_item, shared.use_offhand) {
            (false, _) => None,
            (true, true) => Some(&shared.off_hand),
            (true, false) => Some(&shared.main_hand),
        };
        shared.max_crossbow_charge = crate::items::kinetic::crossbow_charge_ticks(
            use_item.map_or(0, |item| item.quick_charge),
        );
        shared.aggressive = flag::<metadata::Aggressive>(eref);
        shared.charging = meta::<metadata::VexFlags>(eref).is_some_and(|f| f & 0x01 != 0);
    }

    if living {
        shared.invulnerable_ticks = meta::<metadata::Inv>(eref).unwrap_or(0) as f32;
    }
    let head_target_ids = if living {
        [
            meta::<metadata::TargetB>(eref).unwrap_or(0),
            meta::<metadata::TargetC>(eref).unwrap_or(0),
        ]
    } else {
        [0, 0]
    };

    if kind == EntityKind::IronGolem {
        let fraction = health / max_health(100.0);
        shared.crackiness = match fraction {
            f if f < 0.25 => 3,
            f if f < 0.5 => 2,
            f if f < 0.75 => 1,
            _ => 0,
        };
    }

    if kind == EntityKind::WitherSkull {
        shared.skull_dangerous = flag::<metadata::Dangerous>(eref);
    }
    if kind == EntityKind::FireworkRocket {
        shared.shot_at_angle = flag::<metadata::ShotAtAngle>(eref);
    }
    if kind == EntityKind::Trident {
        shared.trident_foil = flag::<metadata::Foil>(eref);
    }
    if kind == EntityKind::EndCrystal {
        shared.shows_bottom = meta::<metadata::ShowBottom>(eref).unwrap_or(true);
        shared.beam_target = meta::<metadata::BeamTarget>(eref)
            .flatten()
            .map(|p| [p.x, p.y, p.z]);
    }
    if instance_of::<metadata::AbstractDisplay>(eref) {
        read_display(eref, view_scale, &mut shared);
    }
    if living {
        shared.dark_ticks_remaining = meta::<metadata::DarkTicksRemaining>(eref).unwrap_or(0);
    }

    let dimensions = eref
        .get_component::<EntityDimensions>()
        .map(|d| (d.width, d.height, d.eye_height))
        .unwrap_or_else(|| {
            let d = EntityDimensions::from(kind);
            (d.width, d.height, d.eye_height)
        });
    let scale = attributes.scale();

    let now_pos = hanging_position(kind, [pos.x, pos.y, pos.z], shared.hanging_direction);
    let halted = matches!(kind, EntityKind::Camel | EntityKind::CamelHusk)
        && (pose != Pose::Standing || shared.dash);

    let is_auto_spin_attack = living && flag::<metadata::AutoSpinAttack>(eref);
    let swell_dir = if living {
        meta::<metadata::SwellDir>(eref).unwrap_or(-1)
    } else {
        -1
    };
    let ignited = living && flag::<metadata::IsIgnited>(eref);
    let max_fuse = meta::<metadata::MaxFuse>(eref).unwrap_or(-1);
    let playing_dead = living && flag::<metadata::PlayingDead>(eref);
    let no_ai = matches!(
        kind,
        EntityKind::Rabbit
            | EntityKind::CopperGolem
            | EntityKind::EnderDragon
            | EntityKind::Piglin
            | EntityKind::PiglinBrute
            | EntityKind::Hoglin
    ) && flag::<metadata::NoAi>(eref);

    let frozen = meta::<metadata::TicksFrozen>(eref).is_some_and(|t| t >= TICKS_REQUIRED_TO_FREEZE);
    let zombifies = |immune: bool| {
        !immune
            && !no_ai
            && crate::renderer::dimension::current()
                != crate::renderer::dimension::Dimension::Nether
    };
    let is_shaking = match kind {
        EntityKind::Skeleton => flag::<metadata::StrayConversion>(eref),
        EntityKind::Zombie | EntityKind::Husk | EntityKind::Drowned => {
            frozen || flag::<metadata::DrownedConversion>(eref)
        }
        EntityKind::ZombieVillager => frozen || flag::<metadata::Converting>(eref),
        EntityKind::Piglin | EntityKind::PiglinBrute => {
            frozen || zombifies(flag::<metadata::AbstractPiglinImmuneToZombification>(eref))
        }
        EntityKind::Hoglin => {
            frozen || zombifies(flag::<metadata::HoglinImmuneToZombification>(eref))
        }
        EntityKind::Strider => frozen || shared.suffocating,
        _ => frozen,
    };

    let (animal, camel_pose, glow) = seat_and_glow(eref, kind, riders.contains(&id));
    let input = TickInput {
        simulate: true,
        pos: now_pos,
        y_rot,
        head_rot: heads.get(&id).copied(),
        x_rot,
        is_living: eref.get_component::<metadata::Health>().is_some(),
        pose,
        dead: health <= 0.0,
        is_in_water: false,
        is_in_lava: false,
        velocity: velocity_map.get(&id).copied(),
        is_shaking,
        is_auto_spin_attack,
        is_invisible: flag::<metadata::Invisible>(eref),
        display_fire: flag::<metadata::OnFire>(eref),
        scale,
        bounding_box_width: dimensions.0,
        bounding_box_height: dimensions.1,
        eye_height: dimensions.2,
        bed_orientation: None,
        walk_factor: walk_factor(kind),
        walk_halted: halted,
        is_passenger: riders.contains(&id),
        swell_dir,
        ignited,
        max_fuse,
        peek_target,
        paddling_left,
        paddling_right,
        lying,
        relax_state_one,
        on_ground: grounded.get(&id).copied().unwrap_or(false),
        playing_dead,
        open_mouth,
        head_targets: [None; 2],
        attached_to: if kind == EntityKind::FireworkRocket {
            eref.get_component::<metadata::AttachedToTarget>()
                .and_then(|t| t.0.0)
        } else {
            None
        },
        attach: None,
        attack_target: None,
        shared: std::sync::Arc::new(shared),
        eating,
        driven: false,
        leash_holder: leash_map.and_then(|m| m.get(&id).copied()),
        outline: glow.outline(),
        camel_pose,
        no_ai,
        dragon_egg_y: None,
        crystals: None,
    };

    let deferred = EntityDeferred {
        head_target_ids,
        variant: if living {
            variant_key::<metadata::WolfVariant>(eref)
                .or_else(|| variant_key::<metadata::CatVariant>(eref))
                .or_else(|| variant_key::<metadata::CowVariant>(eref))
                .or_else(|| variant_key::<metadata::PigVariant>(eref))
                .or_else(|| variant_key::<metadata::ChickenVariant>(eref))
                .or_else(|| variant_key::<metadata::FrogVariant>(eref))
                .or_else(|| painting_variant_key(eref))
                .or_else(|| variant_key::<metadata::ZombieNautilusVariant>(eref))
        } else {
            painting_variant_key(eref)
        },
        sleeping_pos: if living {
            meta::<metadata::SleepingPos>(eref).flatten()
        } else {
            None
        },
        block_pos: AzBlockPos::from(pos),
        eye_pos: AzBlockPos::from(pos.up(dimensions.2 as f64)),
    };
    Pending {
        id,
        kind,
        input,
        deferred,
        fresh: true,
        animal,
        camel_pose,
        glow,
        framed_map,
        skin_wait,
    }
}

fn read_vehicle(eref: &EntityView, kind: EntityKind, shared: &mut ExtrasShared) -> (bool, bool) {
    shared.bubble_time = meta::<metadata::BubbleTime>(eref).unwrap_or(0) as f32;
    shared.hurt_time = meta::<metadata::Hurt>(eref).unwrap_or(0) as f32;
    shared.hurt_dir = meta::<metadata::Hurtdir>(eref).unwrap_or(1) as f32;
    shared.damage = meta::<metadata::Damage>(eref).unwrap_or(0.0);
    shared.display_block = meta::<metadata::CustomDisplayBlock>(eref)
        .and_then(block_state_id)
        .or_else(|| default_display_block(kind, flag::<metadata::Fuel>(eref)));
    shared.display_offset = meta::<metadata::DisplayOffset>(eref).unwrap_or(0);
    (
        flag::<metadata::PaddleLeft>(eref),
        flag::<metadata::PaddleRight>(eref),
    )
}

fn read_armor_stand(eref: &EntityView, shared: &mut ExtrasShared) {
    shared.small = flag::<metadata::Small>(eref);
    shared.show_arms = flag::<metadata::ShowArms>(eref);
    shared.show_base_plate = meta::<metadata::ShowBasePlate>(eref).unwrap_or(true);
    let stand_pose = |rot: Option<azalea::entity::Rotations>| {
        rot.map(|r| [r.x.to_radians(), r.y.to_radians(), r.z.to_radians()])
            .unwrap_or([0.0; 3])
    };
    shared.stand_pose = [
        stand_pose(meta::<metadata::HeadPose>(eref)),
        stand_pose(meta::<metadata::BodyPose>(eref)),
        stand_pose(meta::<metadata::LeftArmPose>(eref)),
        stand_pose(meta::<metadata::RightArmPose>(eref)),
        stand_pose(meta::<metadata::LeftLegPose>(eref)),
        stand_pose(meta::<metadata::RightLegPose>(eref)),
    ];
}

fn read_display(eref: &EntityView, view_scale: f64, shared: &mut ExtrasShared) {
    shared.brightness_override = meta::<metadata::BrightnessOverride>(eref).unwrap_or(-1);
    if let Some(block) = meta::<metadata::BlockDisplayBlockState>(eref).and_then(block_state_id) {
        shared.display_block = Some(block);
    }
    let quat = |q: azalea::entity::Quaternion| [q.x, q.y, q.z, q.w];
    let vec3 = |v: azalea_core::position::Vec3f32| [v.x, v.y, v.z];
    let d = crate::entities::state::Display::default();
    let mut display = crate::entities::state::Display {
        billboard: crate::entities::state::Billboard::from_id(
            meta::<metadata::BillboardRenderConstraints>(eref).unwrap_or(0),
        ),
        translation: meta::<metadata::Translation>(eref)
            .map(vec3)
            .unwrap_or(d.translation),
        scale: meta::<metadata::Scale>(eref).map(vec3).unwrap_or(d.scale),
        left_rotation: meta::<metadata::LeftRotation>(eref)
            .map(quat)
            .unwrap_or(d.left_rotation),
        right_rotation: meta::<metadata::RightRotation>(eref)
            .map(quat)
            .unwrap_or(d.right_rotation),
        view_range: meta::<metadata::ViewRange>(eref).unwrap_or(d.view_range) * view_scale as f32,
        width: meta::<metadata::AbstractDisplayWidth>(eref).unwrap_or(d.width),
        height: meta::<metadata::AbstractDisplayHeight>(eref).unwrap_or(d.height),
        ..d
    };
    if instance_of::<metadata::TextDisplay>(eref) {
        display.text = meta::<metadata::Text>(eref)
            .map(|text| crate::client::chat_text::to_spans(&text))
            .unwrap_or_default();
        display.line_width = meta::<metadata::LineWidth>(eref)
            .map(|w| w as f32)
            .unwrap_or(display.line_width);
        display.background = meta::<metadata::BackgroundColor>(eref)
            .map(|c| c as u32)
            .unwrap_or(display.background);
        display.opacity = meta::<metadata::TextOpacity>(eref).unwrap_or(display.opacity);
        display.flags = meta::<metadata::StyleFlags>(eref).unwrap_or(display.flags);
    }
    if instance_of::<metadata::ItemDisplay>(eref) {
        use crate::items::model::DisplayContext;
        display.item_context = meta::<metadata::ItemDisplayItemDisplay>(eref)
            .and_then(|id| DisplayContext::ALL.get(usize::from(id).checked_sub(1)?))
            .map_or("none", |ctx| ctx.name());
    }
    shared.display = Some(Box::new(display));
}
