use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::EntityUuid;
use azalea::entity::dimensions::EntityDimensions;
use azalea::entity::metadata::{
    AbstractAgeableBaby, AbstractLivingUsingItem, AbstractLivingUsingOffhand, Aggressive, Creepy,
    CustomName, Owneruuid, PiglinBaby, Tame, ZoglinBaby, ZombieBaby,
};
use azalea_registry::builtin::EntityKind;

use super::{AgeFilter, Me, Priority, ShieldMode};
use crate::modules::Store;
use crate::modules::nearby::Seen;
use crate::modules::registry::kill_aura as setting;
use crate::modules::sent::{box_distance, centre, cos_toward, view_vector};
use crate::session::Gamemode;

pub(super) struct Target {
    pub(super) entity: AzEntity,
    pub(super) id: i32,
    pub(super) min: [f64; 3],
    pub(super) max: [f64; 3],
    dist: f64,
    health: f32,
    eye_height: f64,
    player: Option<u128>,
    using: Option<bool>,
    pub(super) blocking: bool,
}

impl Target {
    pub(super) fn body(&self) -> [f64; 3] {
        centre(self.min, self.max)
    }
}

struct Filter {
    eye: [f64; 3],
    range: f64,
    only: Option<i32>,
    me: Option<u128>,
    named: bool,
    tamed: bool,
    passive: bool,
    passive_age: AgeFilter,
    hostile_age: AgeFilter,
}

pub(super) fn find(bot: &Client, s: &Store, me: &Me, only: Option<i32>, max: usize) -> Vec<Target> {
    let filter = Filter {
        eye: me.eye,
        range: s.num(setting::RANGE) as f64,
        only,
        me: me.uuid,
        named: s.flag(setting::IGNORE_NAMED),
        tamed: s.flag(setting::IGNORE_TAMED),
        passive: s.flag(setting::IGNORE_PASSIVE),
        passive_age: s.choice(setting::PASSIVE_AGE),
        hostile_age: s.choice(setting::HOSTILE_AGE),
    };
    let mut found = gather(bot, &filter);

    if found.iter().any(|t| t.player.is_some()) {
        let creative: Vec<bool> = crate::client::tablist::with_lookup(|l| {
            found
                .iter()
                .map(|t| t.player.and_then(|u| l.gamemode(u)) == Some(Gamemode::Creative))
                .collect()
        });
        {
            let equipment = crate::client::tracking::equipment().lock().unwrap();
            for t in found.iter_mut() {
                t.blocking = t.using.is_some_and(|off| {
                    equipment.get(&t.id).is_some_and(|e| {
                        (if off { &e.off_hand } else { &e.main_hand }).id == "shield"
                    })
                });
            }
        }
        let ignore_blocking = s.choice(setting::SHIELD) == ShieldMode::Ignore;
        let mut i = 0;
        found.retain(|t| {
            let keep = !creative[i] && !(ignore_blocking && t.blocking);
            i += 1;
            keep
        });
    }

    sort(&mut found, s.choice(setting::PRIORITY), me);

    let walls = s.num(setting::WALLS_RANGE) as f64;
    let check_walls = only.is_none();
    found
        .into_iter()
        .filter(|t| !check_walls || t.dist <= walls || can_see(bot, me.eye, t))
        .take(max.max(1))
        .collect()
}

fn gather(bot: &Client, f: &Filter) -> Vec<Target> {
    let mut out = Vec::new();
    crate::modules::nearby::each(bot, |e| {
        if f.only.is_some_and(|id| id != e.id) {
            return;
        }
        let Some(health) = e.health.filter(|&h| h > 0.0) else {
            return;
        };
        if !crate::modules::entities::kind_enabled(e.kind) {
            return;
        }
        let b = &e.physics.bounding_box;
        let (min, max) = ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]);
        let dist = box_distance(f.eye, min, max);
        if dist > f.range {
            return;
        }
        if f.named
            && e.world
                .get::<CustomName>(e.entity)
                .is_some_and(|n| n.0.is_some())
        {
            return;
        }
        if f.tamed && tamed_by(&e, f.me) {
            return;
        }
        if f.passive && calm(&e) {
            return;
        }
        if e.protected() || !age_allowed(&e, f.passive_age, f.hostile_age) {
            return;
        }
        let (player, using) = if e.kind == EntityKind::Player {
            let using = e
                .world
                .get::<AbstractLivingUsingItem>(e.entity)
                .is_some_and(|u| u.0)
                .then(|| {
                    e.world
                        .get::<AbstractLivingUsingOffhand>(e.entity)
                        .is_some_and(|o| o.0)
                });
            (
                e.world.get::<EntityUuid>(e.entity).map(|u| u.as_u128()),
                using,
            )
        } else {
            (None, None)
        };
        let eye_height = e
            .world
            .get::<EntityDimensions>(e.entity)
            .map_or((max[1] - min[1]) * 0.85, |d| d.eye_height as f64);
        out.push(Target {
            entity: e.entity,
            id: e.id,
            min,
            max,
            dist,
            health,
            eye_height,
            player,
            using,
            blocking: false,
        });
    });
    out
}

fn tamed_by(e: &Seen<'_>, me: Option<u128>) -> bool {
    let Some(me) = me else {
        return false;
    };
    e.world.get::<Tame>(e.entity).is_some_and(|t| t.0)
        && e.world
            .get::<Owneruuid>(e.entity)
            .and_then(|o| o.0)
            .is_some_and(|owner| owner.as_u128() == me)
}

fn calm(e: &Seen<'_>) -> bool {
    let flag_off = |on: Option<bool>| !on.unwrap_or(false);
    match e.kind {
        EntityKind::Enderman => flag_off(e.world.get::<Creepy>(e.entity).map(|c| c.0)),
        EntityKind::Piglin | EntityKind::ZombifiedPiglin | EntityKind::Wolf => {
            flag_off(e.world.get::<Aggressive>(e.entity).map(|a| a.0))
        }
        _ => false,
    }
}

fn age_allowed(e: &Seen<'_>, passive: AgeFilter, hostile: AgeFilter) -> bool {
    use EntityKind::*;
    let w = e.world;
    let ageable = w.get::<AbstractAgeableBaby>(e.entity);
    let filter = match e.kind {
        Zombie | Husk | Drowned | ZombieVillager | ZombifiedPiglin | Piglin | Hoglin | Zoglin => {
            hostile
        }
        Frog | Parrot => return true,
        _ if ageable.is_some() => passive,
        _ => return true,
    };
    let baby = ageable.is_some_and(|b| b.0)
        || w.get::<ZombieBaby>(e.entity).is_some_and(|b| b.0)
        || w.get::<ZoglinBaby>(e.entity).is_some_and(|b| b.0)
        || w.get::<PiglinBaby>(e.entity).is_some_and(|b| b.0);
    match filter {
        AgeFilter::Adult => !baby,
        AgeFilter::Baby => baby,
        AgeFilter::Both => true,
    }
}

fn sort(found: &mut [Target], priority: Priority, me: &Me) {
    match priority {
        Priority::ClosestAngle => {
            let forward = view_vector(me.camera);
            let angle = |t: &Target| cos_toward(forward, me.eye, t.body()).map_or(0.0, f64::acos);
            found.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
        }
        Priority::LowestDistance => found.sort_by(|a, b| a.dist.total_cmp(&b.dist)),
        Priority::HighestDistance => found.sort_by(|a, b| b.dist.total_cmp(&a.dist)),
        Priority::LowestHealth => found.sort_by(|a, b| a.health.total_cmp(&b.health)),
        Priority::HighestHealth => found.sort_by(|a, b| b.health.total_cmp(&a.health)),
    }
}

fn can_see(bot: &Client, eye: [f64; 3], t: &Target) -> bool {
    let (x, z) = ((t.min[0] + t.max[0]) * 0.5, (t.min[2] + t.max[2]) * 0.5);
    crate::modules::aim_assist::visible(bot, eye, [x, t.min[1], z])
        || crate::modules::aim_assist::visible(bot, eye, [x, t.min[1] + t.eye_height, z])
}
