use std::sync::Mutex;
use std::sync::atomic::Ordering::Relaxed;

use azalea::Client;
use azalea::attack::AttackQueued;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::metadata::{
    AbstractLivingUsingItem, AbstractLivingUsingOffhand, FallFlying, Health, OnFire,
};
use azalea::entity::{
    ActiveEffects, Attributes, EntityKindComponent, EntityUuid, LookDirection, Physics,
};
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::hit_result::HitResult;
use azalea_registry::builtin::{EntityKind, MobEffect};
use azalea_registry::tags::entities::{
    SENSITIVE_TO_BANE_OF_ARTHROPODS, SENSITIVE_TO_IMPALING, SENSITIVE_TO_SMITE,
};

use super::hotbar::held_or_first;
use super::kill_aura::weapons::{Weapon, weapon_of};
use super::registry::{Id, attribute_swap as setting, options};
use super::sent::{Look, ray_hits, view_vector};
use super::{Edge, Phase, Store, store};
use crate::session::{Gamemode, SESSION_EPOCH, SharedMutex, SlotStack};

options! {
    pub enum SwapMode {
        Simple = "Simple",
        Smart = "Smart",
    }
}

const SPEAR_RAY: f64 = 7.0;

const SPEAR_MARGIN: f64 = 0.15;

const FALLING: f64 = 1.5;

static EDGE: Edge = Edge::new(Id::AttributeSwap);

static BACK: Mutex<Option<Back>> = Mutex::new(None);

#[derive(Clone, Copy, Debug)]
struct Back {
    to: u8,
    from: u8,
    ticks: u32,
    epoch: u64,
}

pub fn tick(bot: &Client, shared: &SharedMutex, click: bool, crosshair: Option<&HitResult>) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Started => *BACK.lock().unwrap() = None,
        Phase::Stopped => {
            if let Some(back) = BACK.lock().unwrap().take() {
                swap_back(bot, back);
            }
            return;
        }
        Phase::Running => {}
    }

    {
        let mut slot = BACK.lock().unwrap();
        if let Some(back) = slot.as_mut() {
            if back.ticks > 0 {
                back.ticks -= 1;
            } else {
                let back = *back;
                *slot = None;
                swap_back(bot, back);
            }
        }
    }

    let queued = bot.component::<AttackQueued>().ok().map(|q| q.target);
    if !click && queued.is_none() {
        return;
    }
    let Ok(selected) = bot.selected_hotbar_slot() else {
        return;
    };
    let hotbar = shared.lock().unwrap().session.hotbar.clone();
    if hotbar.len() < 9 {
        return;
    }
    let held = &hotbar[selected as usize];
    if !weapon_allowed(s, held) {
        return;
    }
    let p = Prefs::read(s);
    let swapper = Swapper {
        bot,
        s,
        p: &p,
        hotbar: &hotbar,
        selected,
    };

    if click {
        swapper.on_swing(crosshair);
    }
    if let Some(target) = queued
        && !(p.mode == SwapMode::Simple && s.flag(setting::SWAP_ON_MISS))
    {
        swapper.perform(target);
    }
}

fn weapon_allowed(s: &Store, held: &SlotStack) -> bool {
    if !s.flag(setting::ONLY_ON_WEAPON) {
        return true;
    }
    weapon_of(held.item).is_some_and(|w| super::kill_aura::SWAP_WEAPONS.key_enabled(w as u32))
}

struct Swapper<'a> {
    bot: &'a Client,
    s: &'a Store,
    p: &'a Prefs,
    hotbar: &'a [SlotStack],
    selected: u8,
}

impl Swapper<'_> {
    fn on_swing(&self, crosshair: Option<&HitResult>) {
        let simple = self.p.mode == SwapMode::Simple;
        let on_miss = self.s.flag(setting::SWAP_ON_MISS);
        let entity = match crosshair {
            None => return,
            Some(HitResult::Block(b)) if !b.miss => return,
            Some(HitResult::Block(_)) => None,
            Some(HitResult::Entity(e)) => Some(e),
        };

        if let Some(e) = entity {
            if simple {
                if !on_miss {
                    self.perform(e.entity);
                    return;
                }
            } else if self.within_melee(e.location) {
                self.perform(e.entity);
                return;
            }
        }

        if !simple && self.p.spear {
            if self.s.flag(setting::SPEAR_HITBOX) {
                let target = entity.map(|e| e.entity).or_else(|| spear_target(self.bot));
                if target.is_some() {
                    if let Some(slot) = self.spear_slot(false) {
                        self.swap(slot);
                    }
                    return;
                }
            }
            if self.s.flag(setting::LUNGE)
                && let Some(slot) = self.spear_slot(true)
            {
                self.swap(slot);
                return;
            }
        }

        if !simple || !on_miss {
            return;
        }
        self.swap(self.target_slot());
    }

    fn perform(&self, target: AzEntity) {
        if BACK.lock().unwrap().is_some() {
            return;
        }
        let slot = match self.p.mode {
            SwapMode::Simple => Some(self.target_slot()),
            SwapMode::Smart => self.smart_slot(target),
        };
        if let Some(slot) = slot {
            self.swap(slot);
        }
    }

    fn target_slot(&self) -> u8 {
        (self.s.num(setting::TARGET_SLOT) as u8).clamp(1, 9) - 1
    }

    fn swap(&self, slot: u8) {
        if super::auto_mace::slamming() {
            return;
        }
        let mut back = BACK.lock().unwrap();
        if back.is_some() || slot > 8 || slot == self.selected {
            return;
        }
        crate::play::interaction::select_hotbar_slot(self.bot, slot);
        if self.s.flag(setting::SWAP_BACK) {
            *back = Some(Back {
                to: self.selected,
                from: slot,
                ticks: self.s.num(setting::SWAP_BACK_DELAY).max(0.0) as u32,
                epoch: SESSION_EPOCH.load(Relaxed),
            });
        }
    }

    fn within_melee(&self, at: azalea::Vec3) -> bool {
        let (Ok(eye), Ok(attrs)) = (self.bot.eye_position(), self.bot.component::<Attributes>())
        else {
            return false;
        };
        let range = attrs.entity_interaction_range.calculate();
        at.distance_squared_to(eye) <= range * range
    }

    fn spear_slot(&self, lunge: bool) -> Option<u8> {
        let exclude = self.s.flag(setting::EXCLUDE_LUNGE);
        held_or_first(self.selected, |i: u8| {
            valid_spear(&self.hotbar[i as usize], lunge, exclude)
        })
    }

    fn smart_slot(&self, target: AzEntity) -> Option<u8> {
        let held = &self.hotbar[self.selected as usize];
        let t = read_target(self.bot, target);
        if self.s.flag(setting::SHIELD_BREAKER) && t.blocking {
            if weapon_of(held.item) == Some(Weapon::Axe) {
                return None;
            }
            if let Some(axe) =
                (0..9).find(|&i| weapon_of(self.hotbar[i as usize].item) == Some(Weapon::Axe))
            {
                return Some(axe);
            }
        }
        let fall = self
            .bot
            .component::<Physics>()
            .map_or(0.0, |p| p.fall_distance);
        let gliding = self.bot.component::<FallFlying>().is_ok_and(|f| f.0);
        let ctx = Ctx {
            target: t,
            falling: fall > FALLING && !gliding,
            fall,
        };
        best_slot(self.hotbar, self.selected, self.p, &ctx)
    }
}

fn swap_back(bot: &Client, back: Back) {
    if back.epoch != SESSION_EPOCH.load(Relaxed) {
        return;
    }
    if bot.selected_hotbar_slot().is_ok_and(|s| s == back.from) {
        crate::play::interaction::select_hotbar_slot(bot, back.to);
    }
}

fn spear_target(bot: &Client) -> Option<AzEntity> {
    let eye = bot.eye_position().ok()?;
    let look = {
        let l = bot.component::<LookDirection>().ok()?;
        Look {
            yaw: l.y_rot(),
            pitch: l.x_rot(),
        }
    };
    let (origin, dir) = ([eye.x, eye.y, eye.z], view_vector(look));
    let mut best = None;
    let mut closest = SPEAR_RAY * SPEAR_RAY;
    super::nearby::each(bot, |e| {
        if e.health.is_none_or(|h| h <= 0.0) {
            return;
        }
        let b = &e.physics.bounding_box;
        let min = [
            b.min.x - SPEAR_MARGIN,
            b.min.y - SPEAR_MARGIN,
            b.min.z - SPEAR_MARGIN,
        ];
        let max = [
            b.max.x + SPEAR_MARGIN,
            b.max.y + SPEAR_MARGIN,
            b.max.z + SPEAR_MARGIN,
        ];
        if !ray_hits(origin, dir, SPEAR_RAY, min, max) {
            return;
        }
        let feet = [
            (b.min.x + b.max.x) / 2.0,
            b.min.y,
            (b.min.z + b.max.z) / 2.0,
        ];
        let d2 = (feet[0] - eye.x).powi(2) + (feet[1] - eye.y).powi(2) + (feet[2] - eye.z).powi(2);
        if d2 >= closest {
            return;
        }
        let spectator = e.kind == EntityKind::Player
            && e.world.get::<EntityUuid>(e.entity).is_some_and(|u| {
                crate::client::tablist::with_lookup(|l| l.gamemode(u.as_u128()))
                    == Some(Gamemode::Spectator)
            });
        if !spectator {
            closest = d2;
            best = Some(e.entity);
        }
    });
    best
}

fn valid_spear(stack: &SlotStack, lunge: bool, exclude_lunge: bool) -> bool {
    if weapon_of(stack.item) != Some(Weapon::Spear) {
        return false;
    }
    let has_lunge = level(stack, "lunge") > 0;
    if lunge {
        return has_lunge;
    }
    !exclude_lunge || !has_lunge
}

#[derive(Clone, Copy, Debug, Default)]
struct Target {
    living: bool,
    player: bool,
    on_fire: bool,
    fire_proof: bool,
    undead: bool,
    arthropod: bool,
    aquatic: bool,
    armor: f64,
    health: f32,
    blocking: bool,
}

fn read_target(bot: &Client, e: AzEntity) -> Target {
    let Ok(kind) = bot.entity_component::<EntityKindComponent>(e).map(|k| **k) else {
        return Target::default();
    };
    let living = crate::play::entity_collect::is_living(kind);
    let id = bot
        .entity_component::<MinecraftEntityId>(e)
        .ok()
        .map(|id| id.0);
    let using = bot
        .entity_component::<AbstractLivingUsingItem>(e)
        .is_ok_and(|u| u.0);
    let off_hand = bot
        .entity_component::<AbstractLivingUsingOffhand>(e)
        .is_ok_and(|o| o.0);
    let resistant = bot
        .entity_component::<ActiveEffects>(e)
        .is_ok_and(|fx| fx.get_level(MobEffect::FireResistance).is_some());
    let (armor, fire_protection) = id.map_or((0.0, false), |id| {
        let equipment = crate::client::tracking::equipment().lock().unwrap();
        equipment.get(&id).map_or((0.0, false), |eq| {
            let armor = crate::util::combat::Defense::of(&eq.worn, None).armor as f64;
            (
                armor,
                eq.armor.iter().any(|st| level(st, "fire_protection") > 0),
            )
        })
    });
    Target {
        living,
        player: kind == EntityKind::Player,
        on_fire: bot.entity_component::<OnFire>(e).is_ok_and(|f| f.0),
        fire_proof: living && (resistant || fire_protection),
        undead: SENSITIVE_TO_SMITE.contains(&kind),
        arthropod: SENSITIVE_TO_BANE_OF_ARTHROPODS.contains(&kind),
        aquatic: SENSITIVE_TO_IMPALING.contains(&kind),
        armor: if living { armor } else { 0.0 },
        health: if living {
            bot.entity_component::<Health>(e).map_or(0.0, |h| **h)
        } else {
            0.0
        },
        blocking: living
            && id.is_some_and(|id| {
                crate::play::module_hooks::criticals::shield_raised(id, using, off_hand)
            }),
    }
}

#[derive(Clone, Copy, Debug)]
struct Prefs {
    mode: SwapMode,
    durability: bool,
    sword: bool,
    mace: bool,
    spear: bool,
    other: bool,
    fire_aspect: bool,
    looting: bool,
    sharpness: bool,
    smite: bool,
    bane: bool,
    sweeping: bool,
    regular_mace: bool,
    density: bool,
    breach: bool,
    wind_burst: bool,
    impaling: bool,
}

impl Prefs {
    fn read(s: &Store) -> Prefs {
        Prefs {
            mode: s.choice(setting::MODE),
            durability: s.flag(setting::DURABILITY_SAVER),
            sword: s.flag(setting::SWORD_SWAPPING),
            mace: s.flag(setting::MACE_SWAPPING),
            spear: s.flag(setting::SPEAR_SWAPPING),
            other: s.flag(setting::OTHER_SWAPPING),
            fire_aspect: s.flag(setting::FIRE_ASPECT),
            looting: s.flag(setting::LOOTING),
            sharpness: s.flag(setting::SHARPNESS),
            smite: s.flag(setting::SMITE),
            bane: s.flag(setting::BANE_OF_ARTHROPODS),
            sweeping: s.flag(setting::SWEEPING_EDGE),
            regular_mace: s.flag(setting::REGULAR_MACE),
            density: s.flag(setting::DENSITY),
            breach: s.flag(setting::BREACH),
            wind_burst: s.flag(setting::WIND_BURST),
            impaling: s.flag(setting::IMPALING),
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Ctx {
    target: Target,
    falling: bool,
    fall: f64,
}

fn best_slot(hotbar: &[SlotStack], selected: u8, p: &Prefs, ctx: &Ctx) -> Option<u8> {
    let mut best = None;
    let mut best_score = score(&hotbar[selected as usize], p, ctx);
    for i in 0..9u8 {
        if i == selected {
            continue;
        }
        let stack = &hotbar[i as usize];
        if stack.is_empty() && !p.durability {
            continue;
        }
        let sc = score(stack, p, ctx);
        if sc > best_score {
            best_score = sc;
            best = Some(i);
        }
    }
    best
}

pub(super) fn level(stack: &SlotStack, name: &str) -> i32 {
    stack
        .extra
        .enchantments
        .iter()
        .find(|(n, _)| n == name)
        .map_or(0, |&(_, l)| l)
}

fn score(stack: &SlotStack, p: &Prefs, ctx: &Ctx) -> f64 {
    let mut sc = 0.0;
    if p.durability {
        sc += durability_score(stack);
    }
    if stack.is_empty() {
        return sc;
    }
    sc + combat_score(stack, p, ctx)
}

fn durability_score(stack: &SlotStack) -> f64 {
    let damageable = stack.max_damage > 0 && !stack.unbreakable;
    if !damageable {
        return 4.0;
    }
    f64::from(level(stack, "unbreaking").max(0)) * 0.05
}

fn combat_score(stack: &SlotStack, p: &Prefs, ctx: &Ctx) -> f64 {
    let t = &ctx.target;
    let lvl = |name: &str| f64::from(level(stack, name).max(0));
    let fire = |base: f64| if t.on_fire { base * 1.5 } else { base };
    let mut sc = 0.0;

    if p.sword {
        if p.fire_aspect && !t.on_fire && !t.fire_proof && lvl("fire_aspect") > 0.0 {
            sc += 30.0;
        }
        if p.looting && !t.player && lvl("looting") > 0.0 {
            let execute = (t.living && t.health < 20.0) || t.on_fire;
            sc += lvl("looting") * if execute { 10.0 } else { 5.0 };
        }
        if p.sharpness && lvl("sharpness") > 0.0 {
            sc += fire((1.0 + 0.5 * (lvl("sharpness") - 1.0)) * 3.0);
        }
        if p.smite && t.undead && lvl("smite") > 0.0 {
            sc += fire(lvl("smite") * 5.0);
        }
        if p.bane && t.arthropod && lvl("bane_of_arthropods") > 0.0 {
            sc += fire(lvl("bane_of_arthropods") * 5.0);
        }
        if p.sweeping {
            sc += lvl("sweeping_edge") * 3.0;
        }
    }
    if p.mace {
        if p.breach && t.living && t.armor > 0.0 {
            sc += lvl("breach") * t.armor * 0.3;
        }
        if ctx.falling {
            if p.density && lvl("density") > 0.0 {
                sc += 50.0 + lvl("density") * ctx.fall * 2.0;
            }
            if p.wind_burst {
                sc += lvl("wind_burst") * 20.0;
            }
            if p.regular_mace && stack.item == "mace" {
                sc += 40.0;
            }
        }
    }
    if p.other && p.impaling && t.aquatic {
        sc += lvl("impaling") * 5.0;
    }
    sc
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stack(item: &'static str, max_damage: u16, enchants: &[(&str, i32)]) -> SlotStack {
        let mut st = SlotStack {
            item,
            count: 1,
            max_damage,
            ..SlotStack::default()
        };
        st.extra.make_mut().enchantments =
            enchants.iter().map(|&(n, l)| (n.to_string(), l)).collect();
        st
    }

    fn all_on() -> Prefs {
        Prefs {
            mode: SwapMode::Smart,
            durability: false,
            sword: true,
            mace: true,
            spear: true,
            other: true,
            fire_aspect: true,
            looting: true,
            sharpness: true,
            smite: true,
            bane: true,
            sweeping: true,
            regular_mace: true,
            density: true,
            breach: true,
            wind_burst: true,
            impaling: true,
        }
    }

    fn bar(stacks: &[(usize, SlotStack)]) -> Vec<SlotStack> {
        let mut bar = vec![SlotStack::default(); 9];
        for (i, st) in stacks {
            bar[*i] = st.clone();
        }
        bar
    }

    #[test]
    fn fire_aspect_wins_until_the_target_burns() {
        let bar = bar(&[
            (0, stack("diamond_sword", 1561, &[("sharpness", 5)])),
            (3, stack("iron_sword", 250, &[("fire_aspect", 2)])),
        ]);
        let p = all_on();
        let mut ctx = Ctx {
            target: Target {
                living: true,
                player: true,
                health: 20.0,
                ..Target::default()
            },
            ..Ctx::default()
        };
        assert_eq!(best_slot(&bar, 0, &p, &ctx), Some(3));
        ctx.target.on_fire = true;
        assert_eq!(
            best_slot(&bar, 0, &p, &ctx),
            None,
            "already burning: Sharpness V stays"
        );
    }

    #[test]
    fn a_mace_only_while_falling() {
        let bar = bar(&[
            (0, stack("iron_sword", 250, &[])),
            (5, stack("mace", 500, &[])),
        ]);
        let p = all_on();
        let mut ctx = Ctx::default();
        assert_eq!(best_slot(&bar, 0, &p, &ctx), None);
        ctx.falling = true;
        ctx.fall = 4.0;
        assert_eq!(best_slot(&bar, 0, &p, &ctx), Some(5));
    }

    #[test]
    fn empty_slots_count_only_for_durability() {
        let bar = bar(&[(0, stack("iron_sword", 250, &[]))]);
        let mut p = all_on();
        assert_eq!(best_slot(&bar, 0, &p, &Ctx::default()), None);
        p.durability = true;
        assert_eq!(
            best_slot(&bar, 0, &p, &Ctx::default()),
            Some(1),
            "the first empty slot"
        );
    }

    #[test]
    fn spears_by_lunge() {
        let plain = stack("iron_spear", 250, &[]);
        let lunge = stack("iron_spear", 250, &[("lunge", 2)]);
        assert!(valid_spear(&plain, false, true));
        assert!(!valid_spear(&plain, true, true));
        assert!(valid_spear(&lunge, true, true));
        assert!(
            !valid_spear(&lunge, false, true),
            "excluded from the hitbox swap"
        );
        assert!(valid_spear(&lunge, false, false));
        assert!(!valid_spear(&stack("iron_sword", 250, &[]), false, false));
    }
}
