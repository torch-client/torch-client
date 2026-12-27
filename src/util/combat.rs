use azalea::entity::ActiveEffects;
use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea_core::attribute_modifier_operation::AttributeModifierOperation as Op;
use azalea_core::position::{BlockPos, Vec3};
use azalea_core::registry_holder::RegistryHolder;
use azalea_inventory::ItemStack;
use azalea_inventory::components::{self as comp, EquipmentSlotGroup as Group};
use azalea_registry::builtin::{Attribute, MobEffect};
use azalea_world::ChunkStorage;

use crate::util::mth::lerp_d;

pub(crate) const CRYSTAL_POWER: f32 = 6.0;

pub(crate) const ANCHOR_POWER: f32 = 5.0;

pub(crate) const TNT_MINECART_POWER: f32 = 4.0;

pub(crate) const TNT_MINECART_MAX_POWER: f32 = TNT_MINECART_POWER + 1.5 * 3.15;

pub(crate) const TNT_MINECART_MAX_SPEED: f32 = 5.0;

pub(crate) fn blast(power: f32, distance: f64, exposure: f32) -> f32 {
    let reach = power as f64 * 2.0;
    let d = distance / reach;
    if d > 1.0 {
        return 0.0;
    }
    let p = (1.0 - d) * exposure as f64;
    ((p * p + p) / 2.0 * 7.0 * reach + 1.0) as f32
}

pub(crate) fn seen_percent(
    chunks: &ChunkStorage,
    center: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    gone: Option<BlockPos>,
) -> f32 {
    seen_share(chunks, center, min, max, gone, f64::NEG_INFINITY)
}

pub(crate) fn seen_percent_on_new_block(
    chunks: &ChunkStorage,
    center: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
) -> f32 {
    seen_share(chunks, center, min, max, None, center[1])
}

pub(crate) fn seen_percent_with(
    chunks: &ChunkStorage,
    center: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    added: BlockPos,
) -> f32 {
    let to = Vec3::new(center[0], center[1], center[2]);
    let (mut hits, mut count) = (0u32, 0u32);
    seen_points(min, max, |from| {
        if !crosses_cell(from, to, added) && clear(chunks, from, to) {
            hits += 1;
        }
        count += 1;
    });
    if count == 0 {
        0.0
    } else {
        hits as f32 / count as f32
    }
}

const MAX_SEEN_STEPS: f64 = 7.0;

pub(crate) fn seen_points(min: [f64; 3], max: [f64; 3], mut each: impl FnMut(Vec3)) {
    let step = |i: usize| 1.0 / ((max[i] - min[i]) * 2.0 + 1.0);
    let (xs, ys, zs) = (step(0), step(1), step(2));
    if xs < 0.0 || ys < 0.0 || zs < 0.0 {
        return;
    }
    let least = 1.0 / MAX_SEEN_STEPS;
    let (xs, ys, zs) = (xs.max(least), ys.max(least), zs.max(least));
    let x_offset = (1.0 - (1.0 / xs).floor() * xs) / 2.0;
    let z_offset = (1.0 - (1.0 / zs).floor() * zs) / 2.0;
    let mut xx = 0.0;
    while xx <= 1.0 {
        let mut yy = 0.0;
        while yy <= 1.0 {
            let mut zz = 0.0;
            while zz <= 1.0 {
                each(Vec3::new(
                    lerp_d(xx, min[0], max[0]) + x_offset,
                    lerp_d(yy, min[1], max[1]),
                    lerp_d(zz, min[2], max[2]) + z_offset,
                ));
                zz += zs;
            }
            yy += ys;
        }
        xx += xs;
    }
}

pub(crate) fn clear(chunks: &ChunkStorage, from: Vec3, to: Vec3) -> bool {
    clip(
        chunks,
        ClipContext {
            from,
            to,
            block_shape_type: BlockShapeType::Collider,
            fluid_pick_type: FluidPickType::None,
            held_item: azalea_registry::builtin::ItemKind::Air,
            entity: None,
        },
    )
    .miss
}

pub(crate) fn crosses_cell(from: Vec3, to: Vec3, cell: BlockPos) -> bool {
    let (a, b) = ([from.x, from.y, from.z], [to.x, to.y, to.z]);
    let lo = [f64::from(cell.x), f64::from(cell.y), f64::from(cell.z)];
    let (mut near, mut far) = (0.0_f64, 1.0_f64);
    for i in 0..3 {
        let d = b[i] - a[i];
        if d.abs() < 1e-12 {
            if a[i] < lo[i] || a[i] > lo[i] + 1.0 {
                return false;
            }
            continue;
        }
        let (t0, t1) = ((lo[i] - a[i]) / d, (lo[i] + 1.0 - a[i]) / d);
        near = near.max(t0.min(t1));
        far = far.min(t0.max(t1));
        if near > far {
            return false;
        }
    }
    true
}

fn seen_share(
    chunks: &ChunkStorage,
    center: [f64; 3],
    min: [f64; 3],
    max: [f64; 3],
    gone: Option<BlockPos>,
    floor: f64,
) -> f32 {
    let to = Vec3::new(center[0], center[1], center[2]);
    let (mut hits, mut count) = (0u32, 0u32);
    seen_points(min, max, |from| {
        let end = match gone {
            None => Some(to),
            Some(cell) => short_of_cell(from, to, cell),
        };
        if from.y >= floor && end.is_none_or(|to| clear(chunks, from, to)) {
            hits += 1;
        }
        count += 1;
    });
    if count == 0 {
        0.0
    } else {
        hits as f32 / count as f32
    }
}

fn short_of_cell(from: Vec3, to: Vec3, cell: BlockPos) -> Option<Vec3> {
    let entry = |from: f64, to: f64, lo: i32| {
        let (lo, hi) = (f64::from(lo), f64::from(lo) + 1.0);
        if from < lo {
            (lo - from) / (to - from)
        } else if from > hi {
            (hi - from) / (to - from)
        } else {
            0.0
        }
    };
    let t = entry(from.x, to.x, cell.x)
        .max(entry(from.y, to.y, cell.y))
        .max(entry(from.z, to.z, cell.z))
        - 1e-6;
    (t > 0.0).then(|| {
        Vec3::new(
            from.x + (to.x - from.x) * t,
            from.y + (to.y - from.y) * t,
            from.z + (to.z - from.z) * t,
        )
    })
}

pub(crate) fn scale_difficulty(damage: f32, difficulty: u8) -> f32 {
    match difficulty {
        0 => 0.0,
        1 => (damage / 2.0 + 1.0).min(damage),
        3 => damage * 3.0 / 2.0,
        _ => damage,
    }
}

pub(crate) fn after_armor(damage: f32, armor: f32, toughness: f32) -> f32 {
    after_armor_breach(damage, armor, toughness, 0)
}

#[allow(clippy::manual_clamp, reason = "clamp panics on these bounds")]
pub(crate) fn after_armor_breach(damage: f32, armor: f32, toughness: f32, breach: u32) -> f32 {
    let toughness = 2.0 + toughness / 4.0;
    let real = (armor - damage / toughness).max(armor * 0.2).min(20.0);
    let fraction = (real / 25.0 - 0.15 * breach as f32).clamp(0.0, 1.0);
    damage * (1.0 - fraction)
}

pub(crate) fn smash_bonus(fall: f64, density: u32) -> f32 {
    if fall <= 1.5 {
        return 0.0;
    }
    let damage = if fall <= 3.0 {
        4.0 * fall
    } else if fall <= 8.0 {
        12.0 + 2.0 * (fall - 3.0)
    } else {
        22.0 + fall - 8.0
    };
    (damage + 0.5 * density as f64 * fall) as f32
}

pub(crate) fn smash_hit(base: f32, charge: f32, crit: bool, fall: f64, density: u32) -> f32 {
    let damage = base * (0.2 + charge * charge * 0.8) + smash_bonus(fall, density);
    if crit && charge > 0.9 {
        damage * 1.5
    } else {
        damage
    }
}

pub(crate) fn after_magic(damage: f32, resistance: Option<i32>, protection: f32) -> f32 {
    let mut damage = damage;
    if let Some(amp) = resistance {
        let absorb = 25 - (amp + 1) * 5;
        damage = (damage * absorb as f32 / 25.0).max(0.0);
    }
    if damage <= 0.0 {
        return 0.0;
    }
    damage * (1.0 - protection.clamp(0.0, 20.0) / 25.0)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Worn {
    pub present: bool,
    pub armor: f32,
    pub toughness: f32,
    pub protection: f32,
    pub melee: f32,
    pub durability: f32,
}

impl Worn {
    pub(crate) fn of(stack: &ItemStack, slot: Group, registries: Option<&RegistryHolder>) -> Worn {
        let Some(data) = stack.as_present() else {
            return Worn::default();
        };
        let mut protection = 0.0;
        let mut melee = 0.0;
        if let Some(enchants) = data.get_component::<comp::Enchantments>() {
            for (e, level) in &enchants.levels {
                match crate::play::inventory_bridge::enchantment_name(registries, e).as_str() {
                    "protection" => {
                        protection += *level as f32;
                        melee += *level as f32;
                    }
                    "blast_protection" => protection += 2.0 * *level as f32,
                    _ => {}
                }
            }
        }
        let max = data
            .get_component::<comp::MaxDamage>()
            .map_or(0, |m| m.amount);
        let used = data.get_component::<comp::Damage>().map_or(0, |d| d.amount);
        Worn {
            present: true,
            armor: modifier_total(stack, slot, Attribute::Armor) as f32,
            toughness: modifier_total(stack, slot, Attribute::ArmorToughness) as f32,
            protection,
            melee,
            durability: if max > 0 {
                (1.0 - used as f32 / max as f32).clamp(0.0, 1.0)
            } else {
                1.0
            },
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Defense {
    pub armor: f32,
    pub toughness: f32,
    pub protection: f32,
    pub melee: f32,
    pub resistance: Option<i32>,
}

impl Defense {
    #[allow(clippy::manual_clamp, reason = "clamp keeps a NaN")]
    pub(crate) fn of(worn: &[Worn; 4], resistance: Option<i32>) -> Defense {
        let sum = |f: fn(&Worn) -> f32| worn.iter().map(f).sum::<f32>();
        Defense {
            armor: sum(|w| w.armor).floor().max(0.0).min(30.0),
            toughness: sum(|w| w.toughness).max(0.0).min(20.0),
            protection: sum(|w| w.protection),
            melee: sum(|w| w.melee),
            resistance,
        }
    }
}

pub(crate) fn explosion(
    power: f32,
    center: [f64; 3],
    feet: [f64; 3],
    exposure: f32,
    def: &Defense,
    difficulty: u8,
) -> f32 {
    let d = [
        feet[0] - center[0],
        feet[1] - center[1],
        feet[2] - center[2],
    ];
    let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let raw = blast(power, distance, exposure);
    if raw <= 0.0 {
        return 0.0;
    }
    let damage = scale_difficulty(raw, difficulty);
    let damage = after_armor(damage, def.armor, def.toughness);
    after_magic(damage, def.resistance, def.protection)
}

fn admits(entry: Group, worn: Group) -> bool {
    match entry {
        Group::Any => true,
        Group::Armor => matches!(worn, Group::Head | Group::Chest | Group::Legs | Group::Feet),
        Group::Hand => matches!(worn, Group::Mainhand | Group::Offhand),
        other => other == worn,
    }
}

pub(crate) fn modifier_total(stack: &ItemStack, worn: Group, attribute: Attribute) -> f64 {
    let Some(modifiers) = stack.get_component::<comp::AttributeModifiers>() else {
        return 0.0;
    };
    modifiers
        .modifiers
        .iter()
        .filter(|e| {
            e.kind == attribute && e.modifier.operation == Op::AddValue && admits(e.slot, worn)
        })
        .map(|e| e.modifier.amount)
        .sum()
}

pub(crate) fn attack_damage(held: &ItemStack, effects: &ActiveEffects) -> f32 {
    let level = |e: MobEffect| effects.get_level(e).map_or(0.0, |amp| (amp + 1) as f32);
    1.0 + modifier_total(held, Group::Mainhand, Attribute::AttackDamage) as f32
        + 3.0 * level(MobEffect::Strength)
        - 4.0 * level(MobEffect::Weakness)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smash_bonus_matches_vanilla() {
        assert_eq!(smash_bonus(1.5, 0), 0.0);
        assert_eq!(smash_bonus(3.0, 0), 12.0);
        assert_eq!(smash_bonus(8.0, 0), 22.0);
        assert_eq!(smash_bonus(22.0, 0), 36.0);
        assert_eq!(smash_bonus(22.0, 3), 69.0);
    }

    #[test]
    fn breach_lowers_armor() {
        assert_eq!(after_armor_breach(10.0, 15.0, 0.0, 4), 10.0);
        assert!(after_armor_breach(10.0, 20.0, 12.0, 1) > after_armor(10.0, 20.0, 12.0));
    }

    #[test]
    fn blast_matches_vanilla() {
        assert_eq!(blast(6.0, 0.0, 1.0), 85.0);
        assert_eq!(blast(6.0, 12.0, 1.0), 1.0);
        assert_eq!(blast(6.0, 12.01, 1.0), 0.0);
        assert_eq!(blast(4.0, 4.0, 1.0), 22.0);
        assert_eq!(blast(6.0, 0.0, 0.0), 1.0);
    }

    #[test]
    fn oversized_armor_is_capped() {
        assert!(after_armor_breach(10.0, 500.0, 0.0, 0).is_finite());
        assert!(after_armor_breach(10.0, f32::NAN, 0.0, 0).is_finite());
        let mut worn = [Worn::default(); 4];
        worn[0] = Worn {
            armor: 500.0,
            toughness: 500.0,
            ..Worn::default()
        };
        let def = Defense::of(&worn, None);
        assert_eq!((def.armor, def.toughness), (30.0, 20.0));
    }

    #[test]
    fn a_giant_box_has_a_bounded_grid() {
        let points = |width: f64, height: f64| {
            let mut n = 0;
            seen_points([0.0; 3], [width, height, width], |_| n += 1);
            n
        };
        assert_eq!(points(0.6, 1.8), 45);
        assert!(points(9.6, 28.8) <= 512);
    }

    #[test]
    fn a_ray_stops_at_the_gone_cell() {
        let to = Vec3::new(0.5, 0.5, 0.5);
        let p = short_of_cell(Vec3::new(4.5, 0.5, 0.5), to, BlockPos::new(0, 0, 0)).unwrap();
        assert!(p.x > 1.0 && p.x < 1.0 + 1e-4, "{p:?}");
        assert!(short_of_cell(Vec3::new(0.2, 0.9, 0.5), to, BlockPos::new(0, 0, 0)).is_none());
    }

    #[test]
    fn difficulty_scales_as_player_hurt_server() {
        assert_eq!(scale_difficulty(10.0, 0), 0.0);
        assert_eq!(scale_difficulty(10.0, 1), 6.0);
        assert_eq!(scale_difficulty(1.0, 1), 1.0);
        assert_eq!(scale_difficulty(10.0, 2), 10.0);
        assert_eq!(scale_difficulty(10.0, 3), 15.0);
    }

    #[test]
    fn full_diamond_and_blast_protection() {
        assert!((after_armor(40.0, 20.0, 8.0) - 24.0).abs() < 1e-4);
        assert!((after_magic(24.0, None, 32.0) - 4.8).abs() < 1e-4);
        assert!((after_magic(10.0, Some(0), 0.0) - 8.0).abs() < 1e-4);
        assert_eq!(after_magic(10.0, Some(4), 0.0), 0.0);
    }
}
