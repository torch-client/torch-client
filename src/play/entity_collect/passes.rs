use azalea::entity::metadata;
use azalea_registry::builtin::EntityKind;

use super::*;

pub(super) fn cap_simulation(pending: &mut [Pending], origin: AzVec3) {
    let cap = max_simulated_entities();
    if pending.len() > cap {
        let eye = origin;
        let key = |e: &Pending| {
            let p = e.input.pos;
            let (dx, dy, dz) = (p[0] - eye.x, p[1] - eye.y, p[2] - eye.z);
            (((dx * dx + dy * dy + dz * dz).sqrt() * 0.5) as i32, e.id)
        };
        pending.select_nth_unstable_by_key(cap, key);
        for entry in pending[cap..].iter_mut() {
            entry.input.simulate = false;
        }
    }
}

pub(super) fn resolve_targets(bot: &Client, pending: &mut [Pending]) {
    use azalea::entity::Position;
    use azalea_core::entity_id::MinecraftEntityId;

    if pending
        .iter()
        .any(|p| p.deferred.head_target_ids != [0, 0] || p.input.shared.attack_target != 0)
    {
        use azalea::ecs::query::With;
        use entities::state::TargetBody;
        let mut bodies: HashMap<i32, TargetBody> = HashMap::with_capacity(pending.len());
        for Pending { id, input, .. } in pending.iter() {
            bodies.insert(
                *id,
                TargetBody {
                    feet: input.pos,
                    height: input.bounding_box_height,
                    eye_height: input.eye_height,
                },
            );
        }
        let players = bot
            .nearest_entities::<With<metadata::Player>>()
            .unwrap_or_default();
        let attributes = crate::client::tracking::attributes().lock().unwrap();
        for eref in players.iter() {
            let Some(pos) = eref.get_component::<Position>().map(|p| **p) else {
                continue;
            };
            let Some(pid) = eref.get_component::<MinecraftEntityId>().map(|i| i.0) else {
                continue;
            };
            let pose = eref
                .get_component::<azalea::entity::Pose>()
                .map(|p| *p)
                .unwrap_or_default();
            let scale = EntityAttributes::of(&attributes, pid).scale();
            let dimensions = crate::session::player_dimensions(pose, scale);
            bodies.insert(
                pid,
                TargetBody {
                    feet: [pos.x, pos.y, pos.z],
                    height: dimensions.height,
                    eye_height: dimensions.eye_height,
                },
            );
        }
        drop(attributes);
        for Pending {
            input,
            deferred: extra,
            ..
        } in pending.iter_mut()
        {
            for i in 0..2 {
                let target = extra.head_target_ids[i];
                input.head_targets[i] = (target != 0)
                    .then(|| bodies.get(&target).map(TargetBody::eye))
                    .flatten();
            }
            let target = input.shared.attack_target;
            input.attack_target = (target != 0)
                .then(|| bodies.get(&target).copied())
                .flatten();
        }
    }
}

pub(super) fn hand_out_crystals(pending: &mut [Pending]) {
    if pending.iter().any(|p| p.kind == EntityKind::EnderDragon) {
        let crystals: std::sync::Arc<[entities::animation::CrystalBody]> = pending
            .iter()
            .filter(|p| p.kind == EntityKind::EndCrystal)
            .map(|p| entities::animation::CrystalBody {
                id: p.id,
                pos: p.input.pos,
                width: p.input.bounding_box_width,
                height: p.input.bounding_box_height,
            })
            .collect();
        for p in pending
            .iter_mut()
            .filter(|p| p.kind == EntityKind::EnderDragon)
        {
            p.input.crystals = Some(crystals.clone());
        }
    }
}

pub(super) fn resolve_world(bot: &Client, pending: &mut [Pending]) {
    let world = bot.world().ok();
    let guard = world.as_ref().map(|w| w.read());
    let level = guard.as_deref();
    let registries = level.map(|g| &g.registries);
    par_for_each_mut(pending, |entry| {
        let Pending {
            kind,
            input,
            deferred: extra,
            fresh,
            ..
        } = entry;
        if entities::animation::is_display(*kind) {
            return;
        }
        use azalea::block::fluid_state::FluidKind;
        use azalea::entity::dimensions::EntityDimensions;
        let bed = extra
            .sleeping_pos
            .and_then(|pos| level.and_then(|g| g.get_block_state(pos)))
            .and_then(bed_orientation);
        let feet = level
            .and_then(|g| g.get_fluid_state(extra.block_pos))
            .map(|f| f.kind);
        let eyes = level
            .and_then(|g| g.get_fluid_state(extra.eye_pos))
            .map(|f| f.kind);
        let variant = (*fresh || (input.shared.variant.is_none() && extra.variant.is_some()))
            .then(|| resolve_variant(registries, extra.variant));

        input.bed_orientation = bed;
        if bed.is_some() {
            input.eye_height = EntityDimensions::from(*kind).eye_height * input.scale;
        }
        input.is_in_water = matches!(feet, Some(FluidKind::Water));
        input.is_in_lava = matches!(feet, Some(FluidKind::Lava));
        if *kind == EntityKind::EnderDragon {
            input.dragon_egg_y = level.and_then(|g| {
                crate::renderer::particles::column_height(
                    g,
                    [0, 0, 0],
                    azalea_core::heightmap_kind::HeightmapKind::MotionBlockingNoLeaves,
                )
            });
        }
        let on_land = !matches!(feet, Some(FluidKind::Water));
        let under_water = match (crate::play::riding::Hull::of(*kind), level) {
            (Some(_), Some(g)) => {
                let [x, y, z] = input.pos;
                let hull = EntityDimensions::from(*kind)
                    .make_bounding_box(azalea_core::position::Vec3::new(x, y, z));
                crate::play::riding::hull_under_water(g, &hull)
            }
            _ => matches!(eyes, Some(FluidKind::Water)),
        };
        let variant_moved = variant.as_ref().is_some_and(|v| *v != input.shared.variant);
        if variant_moved
            || input.shared.on_land != on_land
            || input.shared.under_water != under_water
        {
            let shared = input.shared_mut();
            if let Some(variant) = variant {
                shared.variant = variant;
            }
            shared.on_land = on_land;
            shared.under_water = under_water;
        }
    });
}

pub(super) fn file_cache(
    pending: &[Pending],
    cache: &mut HashMap<i32, MetaCache>,
    dirty: &mut HashMap<i32, u8>,
) {
    let first_seen: Vec<i32> = pending
        .iter()
        .filter(|p| p.fresh && !cache.contains_key(&p.id))
        .map(|p| p.id)
        .collect();

    for Pending {
        id,
        kind,
        input,
        deferred: extra,
        fresh,
        framed_map,
        skin_wait,
        ..
    } in pending
    {
        if *fresh {
            if input.shared.anger_ticks == 0 {
                cache.insert(
                    *id,
                    MetaCache {
                        kind: *kind,
                        input: input.clone(),
                        variant: extra.variant,
                        head_target_ids: extra.head_target_ids,
                        sleeping_pos: extra.sleeping_pos,
                        framed_map: *framed_map,
                        skin_wait: *skin_wait,
                    },
                );
            } else {
                cache.remove(id);
            }
            if let Some(n) = dirty.get_mut(id) {
                *n -= 1;
                if *n == 0 {
                    dirty.remove(id);
                }
            }
        }
    }
    for id in first_seen {
        dirty.entry(id).or_insert(1);
    }
}

pub(super) fn stop_uncontrolled_paddles(pending: &mut [Pending], mounts: &HashMap<i32, Mount>) {
    let uncontrolled: Vec<usize> = pending
        .iter()
        .enumerate()
        .filter(|(_, p)| p.input.paddling_left || p.input.paddling_right)
        .filter(|(_, p)| {
            let first = mounts
                .iter()
                .find(|(_, m)| m.vehicle == p.id && m.index == 0)
                .map(|(rider, _)| *rider);
            first.is_none_or(|rider| {
                pending
                    .iter()
                    .find(|q| q.id == rider)
                    .is_some_and(|q| !q.input.is_living)
            })
        })
        .map(|(i, _)| i)
        .collect();
    for i in uncontrolled {
        pending[i].input.paddling_left = false;
        pending[i].input.paddling_right = false;
    }
}

pub(super) fn apply_driven(
    pending: &mut [Pending],
    driven: Option<crate::play::riding::DrivenPose>,
) {
    if let Some(d) = driven
        && let Some(p) = pending.iter_mut().find(|p| p.id == d.id)
    {
        p.input.driven = true;
        p.input.pos = [d.pos.x, d.pos.y, d.pos.z];
        p.input.y_rot = d.y_rot;
        p.input.x_rot = d.x_rot;
        if let Some([left, right]) = d.paddles {
            p.input.paddling_left = left;
            p.input.paddling_right = right;
        }
    }
}

pub(super) fn evict_tracking_maps(live_ids: &HashSet<i32>, seen_players: &HashSet<i32>) {
    let only_live = |id: &i32| live_ids.contains(id);
    let live = |id: &i32| live_ids.contains(id) || seen_players.contains(id);
    evict(meta_index_18(), only_live);
    evict(add_entity_data(), only_live);
    evict(crate::client::tracking::displays(), only_live);
    meta_cache().lock().unwrap().retain(|id, _| only_live(id));
    evict(crate::client::tracking::meta_dirty(), only_live);
    evict(velocities(), only_live);
    evict(crate::client::tracking::cart_lerps(), only_live);
    crate::play::item_pickup::taken()
        .lock()
        .unwrap()
        .retain(only_live);
    evict(crate::client::tracking::leashes(), only_live);
    let local = crate::client::tracking::local_entity_id();
    evict(crate::client::tracking::attributes(), |id| {
        live(id) || *id == local
    });
    evict(passengers(), |id| live(id) || *id == local);
    evict(on_grounds(), live);
    evict(head_yaws(), live);
    evict(equipment(), live);
}
