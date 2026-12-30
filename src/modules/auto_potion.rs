use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::Physics;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::OnFire;
use azalea_inventory::ItemStackData;
use azalea_inventory::components::PotionContents;
use azalea_registry::builtin::{EntityKind, ItemKind, Potion};

use super::auto_totem::{self, Screen};
use super::auto_web::{corners, ping_ticks};
use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::hotbar::{Restore, stands};
use super::registry::{Id, auto_potion as setting};
use super::sent::{Look, box_distance, outline_trace};
use super::throws::{self, Aimer, Armed};
use super::turn::put_look;
use super::{Edge, MS_PER_TICK, Phase, Store, delay_ticks, store};
use crate::play::interaction::{hold_off_repeat, is_using_item};
use crate::play::inventory_bridge::swap_with_hotbar;
use crate::session::SharedMutex;

const PITCH: f32 = 90.0;
const TIMEOUT: i64 = 20;
const GROUND: f64 = 3.2;
const FLIGHT: i64 = 10;
const DRINK_TICKS: i64 = 32;
const LONGEST_DRINK: i64 = 100;
const ANSWER: i64 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Brew {
    Healing,
    FireResistance,
    Regeneration,
    Strength,
    Speed,
}

const COUNT: usize = Brew::Speed as usize + 1;

const BREWS: [Brew; COUNT] = [
    Brew::Healing,
    Brew::FireResistance,
    Brew::Regeneration,
    Brew::Strength,
    Brew::Speed,
];

impl Brew {
    fn effect(self) -> &'static str {
        match self {
            Brew::Healing => "instant_health",
            Brew::FireResistance => "fire_resistance",
            Brew::Regeneration => "regeneration",
            Brew::Strength => "strength",
            Brew::Speed => "speed",
        }
    }

    fn name(self) -> String {
        crate::gui::tooltip::translate(&format!("effect.minecraft.{}", self.effect()), &[])
    }
}

fn brew_of(potion: Potion) -> Option<(Brew, i32)> {
    Some(match potion {
        Potion::Healing => (Brew::Healing, 0),
        Potion::StrongHealing => (Brew::Healing, 1),
        Potion::FireResistance | Potion::LongFireResistance => (Brew::FireResistance, 0),
        Potion::Regeneration | Potion::LongRegeneration => (Brew::Regeneration, 0),
        Potion::StrongRegeneration => (Brew::Regeneration, 1),
        Potion::Strength | Potion::LongStrength => (Brew::Strength, 0),
        Potion::StrongStrength => (Brew::Strength, 1),
        Potion::Swiftness | Potion::LongSwiftness => (Brew::Speed, 0),
        Potion::StrongSwiftness => (Brew::Speed, 1),
        _ => return None,
    })
}

fn potion_of(data: &ItemStackData) -> Option<(Brew, i32, bool)> {
    let splash = match data.kind {
        ItemKind::SplashPotion => true,
        ItemKind::Potion => false,
        _ => return None,
    };
    let (brew, amplifier) = brew_of(data.get_component::<PotionContents>()?.potion?)?;
    Some((brew, amplifier, splash))
}

static EDGE: Edge = Edge::new(Id::AutoPotion);

static BUSY: AtomicBool = AtomicBool::new(false);
static DRINKING: AtomicBool = AtomicBool::new(false);
static STILL: AtomicBool = AtomicBool::new(false);
static LOOK_OUT: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Run {
    job: Option<Job>,
    aimer: Aimer,
    restore: Option<Restore>,
    next: i64,
    until: [i64; COUNT],
    back_at: i64,
    last_slot: Option<u8>,
    next_refill: i64,
    still: Option<i64>,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        aimer: Aimer::IDLE,
        restore: None,
        next: 0,
        until: [0; COUNT],
        back_at: 0,
        last_slot: None,
        next_refill: 0,
        still: None,
        feedback: Feedback::NEW,
    };
}

#[derive(Clone, Copy)]
struct Job {
    started: i64,
    look: Look,
    armed: Armed,
    brew: Brew,
    splash: bool,
    drinking: Option<i64>,
}

impl Job {
    fn pitch(self) -> Option<f32> {
        self.splash.then_some(PITCH)
    }
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoPotion)
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn drinking() -> bool {
    DRINKING.load(Relaxed)
}

pub(super) fn standing() -> bool {
    enabled() && STILL.load(Relaxed)
}

pub fn drives_camera() -> bool {
    LOOK_OUT.load(Relaxed)
}

pub fn steer(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    let mut run = RUN.lock().unwrap();
    let want = run.job.and_then(Job::pitch);
    run.aimer.steer(
        bot,
        Look { yaw, pitch },
        flags,
        store().choice(setting::ROTATE),
        want,
    )
}

pub fn use_gate(bot: &Client, shared: &SharedMutex, held: bool, clicked: bool) -> (bool, bool) {
    let hand = (held, clicked);
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return hand,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            BUSY.store(false, Relaxed);
            LOOK_OUT.store(false, Relaxed);
            STILL.store(false, Relaxed);
            shared.lock().unwrap().session.auto_potion = None;
            return if DRINKING.swap(false, Relaxed) {
                (false, false)
            } else {
                hand
            };
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            DRINKING.store(false, Relaxed);
        }
        Phase::Running => {}
    }
    STILL.store(false, Relaxed);

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    let camera = throws::camera_look(shared);
    if run.job.is_none() && now >= run.next {
        run.job = start(bot, shared, s, run, camera, now);
    }
    let mut button = hand;
    if let Some(job) = run.job {
        run.job = if job.splash {
            throw(bot, shared, s, run, job, now)
        } else {
            drink(bot, shared, s, run, job, now, &mut button)
        };
    }
    DRINKING.store(run.job.is_some_and(|job| job.drinking.is_some()), Relaxed);
    if run.job.is_none() && now >= run.back_at && !is_using_item() {
        Restore::release(&mut run.restore, bot, now, true);
    }
    if !(s.flag(setting::REFILL)
        && run.job.is_none()
        && run.restore.is_none()
        && refill(bot, shared, s, run, now))
    {
        run.still = None;
    }
    let busy = run.job.is_some() || run.restore.is_some();
    throws::hold_hand(&BUSY, Owner::Potion, busy, now);

    let want = run.job.and_then(Job::pitch);
    let aim = run
        .aimer
        .camera(bot, camera, s.choice(setting::ROTATE), want, now);
    put_look(shared, &LOOK_OUT, aim, |s| &mut s.auto_potion);
    button
}

struct Vitals {
    health: f32,
    burning: bool,
    ground: bool,
    wet: bool,
    enemy: f64,
    active: [Option<(i32, i32)>; COUNT],
}

struct Rules {
    on: [bool; COUNT],
    health: f32,
    regen_health: f32,
    renew: i32,
    fight: f64,
    clear: Option<f64>,
}

impl Rules {
    fn read(s: &Store) -> Rules {
        Rules {
            on: [
                setting::HEALING,
                setting::FIRE,
                setting::REGEN,
                setting::STRENGTH,
                setting::SPEED,
            ]
            .map(|h| s.flag(h)),
            health: s.num(setting::HEALTH),
            regen_health: s.num(setting::REGEN_HEALTH),
            renew: (s.num(setting::RENEW) * 1000.0 / MS_PER_TICK) as i32,
            fight: f64::from(s.num(setting::ENEMY_RANGE)),
            clear: s
                .flag(setting::DRINK)
                .then(|| f64::from(s.num(setting::DRINK_RANGE))),
        }
    }

    fn uses(&self, brew: Brew, splash: bool) -> bool {
        self.on[brew as usize] && (splash || self.clear.is_some())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Stock {
    brew: Brew,
    amplifier: i32,
    splash: bool,
    slot: Option<u8>,
    cooling: bool,
}

fn stock(bot: &Client, selected: u8) -> Vec<Stock> {
    let Ok(inv) = bot.component::<Inventory>() else {
        return Vec::new();
    };
    let menu = &inv.inventory_menu;
    let first = *menu.hotbar_slots_range().start();
    let hotbar = std::iter::once(selected)
        .chain((0..9).filter(|&k| k != selected))
        .map(Some);
    std::iter::once(None)
        .chain(hotbar)
        .filter_map(|slot: Option<u8>| {
            let data = menu
                .slot(slot.map_or(45, |k| first + usize::from(k)))?
                .as_present()?;
            let (brew, amplifier, splash) = potion_of(data)?;
            let cooling = crate::client::cooldowns::stack_percent(data) > 0;
            Some(Stock {
                brew,
                amplifier,
                splash,
                slot,
                cooling,
            })
        })
        .collect()
}

fn wanted(brew: Brew, amplifier: i32, v: &Vitals, r: &Rules) -> bool {
    let active = v.active[brew as usize];
    match brew {
        Brew::Healing => v.health <= r.health,
        Brew::FireResistance => v.burning && active.is_none(),
        Brew::Regeneration => v.health <= r.regen_health && active.is_none(),
        Brew::Strength | Brew::Speed => {
            v.enemy <= r.fight
                && active.is_none_or(|(amp, left)| left <= r.renew && amplifier >= amp)
        }
    }
}

fn choose(stock: &[Stock], v: &Vitals, r: &Rules, until: &[i64; COUNT], now: i64) -> Option<Stock> {
    let due = |brew: Brew, splash: bool| {
        stock
            .iter()
            .copied()
            .find(|x| {
                x.brew == brew
                    && x.splash == splash
                    && r.uses(brew, splash)
                    && wanted(brew, x.amplifier, v, r)
            })
            .filter(|_| !splash || v.ground)
    };
    let clear = r.clear.is_some_and(|clear| v.enemy > clear) && (v.ground || v.wet);
    BREWS
        .into_iter()
        .filter(|&brew| now >= until[brew as usize])
        .find_map(|brew| due(brew, true).or_else(|| due(brew, false).filter(|_| clear)))
}

fn vitals(bot: &Client, shared: &SharedMutex, stock: &[Stock]) -> Option<Vitals> {
    let health = bot.health().ok()?;
    if health <= 0.0 {
        return None;
    }
    let active = {
        let st = shared.lock().unwrap();
        BREWS.map(|brew| {
            let e = crate::play::mob_effects::find(&st.session.active_effects, brew.effect())?;
            let left = if e.is_infinite() {
                i32::MAX
            } else {
                e.duration
            };
            (left > 0).then_some((e.amplifier, left))
        })
    };
    let (lava, water, body) = {
        let p = bot.component::<Physics>().ok()?;
        (p.is_in_lava(), p.is_in_water(), corners(&p.bounding_box))
    };
    let burning = lava || bot.component::<OnFire>().is_ok_and(|f| f.0);
    let mut enemy = f64::INFINITY;
    if stock
        .iter()
        .any(|x| !x.splash || matches!(x.brew, Brew::Strength | Brew::Speed))
    {
        let middle = super::sent::centre(body.0, body.1);
        super::nearby::each(bot, |e| {
            if e.kind == EntityKind::Player && e.health.is_none_or(|h| h > 0.0) && !e.protected() {
                let (min, max) = corners(&e.physics.bounding_box);
                enemy = enemy.min(box_distance(middle, min, max));
            }
        });
    }
    Some(Vitals {
        health,
        burning,
        ground: grounded(bot),
        wet: lava || water,
        enemy,
        active,
    })
}

fn start(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    camera: Look,
    now: i64,
) -> Option<Job> {
    let r = Rules::read(s);
    let selected = bot.selected_hotbar_slot().ok()?;
    let stock = stock(bot, selected);
    let low = r.on[Brew::Healing as usize] && bot.health().is_ok_and(|h| h <= r.health);
    if (stock.is_empty() && !low) || !throws::allowed(bot, shared) {
        return None;
    }
    let v = vitals(bot, shared, &stock)?;
    if low
        && !stock
            .iter()
            .any(|x| x.brew == Brew::Healing && r.uses(x.brew, x.splash))
        && s.flag(setting::FEEDBACK)
    {
        run.feedback
            .once(shared, now, crate::lang::tr!("modmsg.auto_potion.missing"));
    }
    let pick = choose(&stock, &v, &r, &run.until, now)?;
    if pick.cooling || hands::taken(Owner::Potion, now, hands::ANY) {
        return None;
    }
    run.aimer.start(s.range(setting::TURN));
    let switch = delay_ticks(s.range(setting::SWITCH));
    run.restore = run.restore.or_else(super::auto_eat::slot);
    let armed = Armed::take(&mut run.restore, bot, selected, pick.slot, switch, now);
    if pick.slot.is_some() {
        run.last_slot = pick.slot;
    }
    Some(Job {
        started: now,
        look: camera,
        armed,
        brew: pick.brew,
        splash: pick.splash,
        drinking: None,
    })
}

fn used(bot: &Client, s: &Store, run: &mut Run, brew: Brew, shows: i64, now: i64) {
    run.next = now + delay_ticks(s.range(setting::DELAY)).max(1);
    run.back_at = now + 1;
    if brew != Brew::Healing {
        run.until[brew as usize] = now + shows + ping_ticks(bot) + ANSWER;
    }
}

fn throw(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    job: Job,
    now: i64,
) -> Option<Job> {
    if now > job.started + TIMEOUT || job.armed.lost(bot) || !throws::allowed(bot, shared) {
        return None;
    }
    if now < job.armed.ready || !throws::aimed(bot, PITCH) {
        return Some(job);
    }
    if job.armed.throw(bot, shared) {
        used(bot, s, run, job.brew, FLIGHT, now);
        run.aimer.turn_back(job.look, now);
        if s.flag(setting::FEEDBACK) {
            let line = match job.brew {
                Brew::Healing => crate::lang::tr!("modmsg.auto_potion.thrown").to_string(),
                brew => crate::lang::trf!("modmsg.auto_potion.threw", brew.name()),
            };
            run.feedback.event(shared, now, line);
        }
    }
    None
}

fn drink(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    mut job: Job,
    now: i64,
    button: &mut (bool, bool),
) -> Option<Job> {
    let Some(began) = job.drinking else {
        if now > job.started + TIMEOUT || job.armed.lost(bot) || !throws::allowed(bot, shared) {
            return None;
        }
        if now < job.armed.ready {
            return Some(job);
        }
        if job.armed.throw(bot, shared) && is_using_item() {
            job.drinking = Some(now);
            *button = (true, false);
            return Some(job);
        }
        used(bot, s, run, job.brew, 0, now);
        return None;
    };
    if is_using_item() {
        let refused = now - began > LONGEST_DRINK;
        if refused || (job.brew != Brew::Healing && splash_due(bot, s)) {
            run.next = if refused {
                now + LONGEST_DRINK
            } else {
                now + 1
            };
            run.back_at = now + 1;
            *button = (false, false);
            return None;
        }
        hold_off_repeat();
        *button = (true, false);
        return Some(job);
    }
    let drunk = now - began >= DRINK_TICKS - 1;
    used(bot, s, run, job.brew, 0, now);
    if !drunk {
        run.until[job.brew as usize] = 0;
    } else if s.flag(setting::FEEDBACK) {
        let line = crate::lang::trf!("modmsg.auto_potion.drank", job.brew.name());
        run.feedback.event(shared, now, line);
    }
    None
}

fn splash_due(bot: &Client, s: &Store) -> bool {
    s.flag(setting::HEALING)
        && bot
            .health()
            .is_ok_and(|h| h > 0.0 && h <= s.num(setting::HEALTH))
        && bot.selected_hotbar_slot().is_ok_and(|held| {
            stock(bot, held)
                .iter()
                .any(|x| x.brew == Brew::Healing && x.splash)
        })
}

fn grounded(bot: &Client) -> bool {
    let (Ok(eye), Ok(world)) = (bot.eye_position(), bot.world()) else {
        return false;
    };
    let eye = [eye.x, eye.y, eye.z];
    !outline_trace(&world.read(), eye, [eye[0], eye[1] - GROUND, eye[2]]).miss
}

fn refill(bot: &Client, shared: &SharedMutex, s: &Store, run: &mut Run, now: i64) -> bool {
    if now < run.next_refill || is_using_item() {
        return false;
    }
    let Some(screen) = auto_totem::screen(&shared.lock().unwrap()) else {
        return false;
    };
    let free_hand = match screen {
        Screen::Slots => false,
        Screen::Hand if s.flag(setting::ILLEGIT) && !super::auto_mace::engaged() => true,
        _ => return false,
    };
    if auto_totem::standing()
        || auto_totem::moving()
        || super::auto_cart::standing()
        || hands::taken(Owner::Potion, now, hands::ANY)
    {
        return false;
    }
    let Some((source, target)) = next_move(bot, s, run.last_slot) else {
        return false;
    };
    if free_hand {
        let up = now - *run.still.get_or_insert(now);
        STILL.store(true, Relaxed);
        let speed = bot
            .component::<Physics>()
            .map_or(0.0, |p| p.velocity.x.hypot(p.velocity.z));
        if !stands(up, speed) {
            return true;
        }
    }
    if swap_with_hotbar(bot, source, target) {
        run.next_refill =
            now + delay_ticks(s.range(setting::REFILL_DELAY)).max(ping_ticks(bot) + ANSWER);
    }
    free_hand
}

fn next_move(bot: &Client, s: &Store, last: Option<u8>) -> Option<(u16, u8)> {
    let r = Rules::read(s);
    let inv = bot.component::<Inventory>().ok()?;
    if inv.carried.is_present() || inv.container_menu.is_some() {
        return None;
    }
    let menu = &inv.inventory_menu;
    let first = *menu.hotbar_slots_range().start();
    let used = |i: usize| {
        let (brew, _, splash) = potion_of(menu.slot(i)?.as_present()?)?;
        r.uses(brew, splash).then_some((brew, splash))
    };
    let mut counts = [0; COUNT];
    for (brew, _) in menu.hotbar_slots_range().filter_map(used) {
        counts[brew as usize] += 1;
    }
    let bag: Vec<(u16, Brew, bool)> = menu
        .player_slots_without_hotbar_range()
        .filter_map(|i| used(i).map(|(brew, splash)| (i as u16, brew, splash)))
        .collect();
    let source = next_refill(&bag, &counts, s.num(setting::KEEP) as usize)?;
    let empty = |k: u8| {
        menu.slot(first + usize::from(k))
            .is_some_and(|x| x.is_empty())
    };
    Some((
        source,
        refill_slot(s.choice(setting::SLOT).fixed(), last, empty)?,
    ))
}

fn next_refill(bag: &[(u16, Brew, bool)], counts: &[usize; COUNT], keep: usize) -> Option<u16> {
    if counts.iter().sum::<usize>() >= keep {
        return None;
    }
    bag.iter()
        .min_by_key(|&&(slot, brew, splash)| (counts[brew as usize], brew as usize, !splash, slot))
        .map(|&(slot, ..)| slot)
}

fn refill_slot(fixed: Option<u8>, last: Option<u8>, empty: impl Fn(u8) -> bool) -> Option<u8> {
    match fixed {
        Some(k) => Some(k).filter(|&k| empty(k)),
        None => last
            .filter(|&k| empty(k))
            .or_else(|| (0..9).find(|&k| empty(k))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RULES: Rules = Rules {
        on: [true; COUNT],
        health: 10.0,
        regen_health: 14.0,
        renew: 100,
        fight: 24.0,
        clear: Some(12.0),
    };

    fn well() -> Vitals {
        Vitals {
            health: 20.0,
            burning: false,
            ground: true,
            wet: false,
            enemy: f64::INFINITY,
            active: [None; COUNT],
        }
    }

    fn potion(brew: Brew, splash: bool, slot: u8) -> Stock {
        Stock {
            brew,
            amplifier: 0,
            splash,
            slot: Some(slot),
            cooling: false,
        }
    }

    fn pick(stock: &[Stock], v: &Vitals, r: &Rules) -> Option<u8> {
        choose(stock, v, r, &[0; COUNT], 100).and_then(|x| x.slot)
    }

    #[test]
    fn brews_are_listed_in_order() {
        for (i, brew) in BREWS.into_iter().enumerate() {
            assert_eq!(brew as usize, i);
        }
    }

    #[test]
    fn every_strength_of_a_potion_counts() {
        assert_eq!(brew_of(Potion::StrongHealing), Some((Brew::Healing, 1)));
        assert_eq!(brew_of(Potion::LongStrength), Some((Brew::Strength, 0)));
        assert_eq!(brew_of(Potion::StrongSwiftness), Some((Brew::Speed, 1)));
        assert_eq!(brew_of(Potion::Harming), None);
    }

    #[test]
    fn healing_goes_first_and_only_on_low_health() {
        let stock = [
            potion(Brew::Regeneration, true, 0),
            potion(Brew::Healing, true, 1),
        ];
        assert_eq!(
            pick(
                &stock,
                &Vitals {
                    health: 9.0,
                    ..well()
                },
                &RULES
            ),
            Some(1)
        );
        assert_eq!(
            pick(
                &stock,
                &Vitals {
                    health: 13.0,
                    ..well()
                },
                &RULES
            ),
            Some(0)
        );
        assert_eq!(pick(&stock, &well(), &RULES), None);
        let mut off = RULES;
        off.on[Brew::Healing as usize] = false;
        assert_eq!(
            pick(
                &stock,
                &Vitals {
                    health: 9.0,
                    ..well()
                },
                &off
            ),
            Some(0)
        );
    }

    #[test]
    fn fire_resistance_waits_for_a_fire() {
        let stock = [potion(Brew::FireResistance, true, 4)];
        assert_eq!(pick(&stock, &well(), &RULES), None);
        let mut v = Vitals {
            burning: true,
            ..well()
        };
        assert_eq!(pick(&stock, &v, &RULES), Some(4));
        v.active[Brew::FireResistance as usize] = Some((0, 5));
        assert_eq!(pick(&stock, &v, &RULES), None);
    }

    #[test]
    fn strength_is_renewed_in_a_fight_by_one_as_strong() {
        let stock = [potion(Brew::Strength, true, 0)];
        assert_eq!(
            pick(
                &stock,
                &Vitals {
                    enemy: 30.0,
                    ..well()
                },
                &RULES
            ),
            None
        );
        let mut v = Vitals {
            enemy: 5.0,
            ..well()
        };
        assert_eq!(pick(&stock, &v, &RULES), Some(0));
        v.active[Brew::Strength as usize] = Some((0, 101));
        assert_eq!(pick(&stock, &v, &RULES), None);
        v.active[Brew::Strength as usize] = Some((0, 100));
        assert_eq!(pick(&stock, &v, &RULES), Some(0));
        v.active[Brew::Strength as usize] = Some((1, 100));
        assert_eq!(pick(&stock, &v, &RULES), None);
    }

    #[test]
    fn a_splash_goes_before_a_drink_and_a_drink_needs_room() {
        let both = [potion(Brew::Speed, false, 0), potion(Brew::Speed, true, 1)];
        let drink = &both[..1];
        let v = |enemy| Vitals { enemy, ..well() };
        assert_eq!(pick(&both, &v(20.0), &RULES), Some(1));
        assert_eq!(pick(drink, &v(20.0), &RULES), Some(0));
        assert_eq!(pick(drink, &v(12.0), &RULES), None);
        assert_eq!(
            pick(
                drink,
                &v(20.0),
                &Rules {
                    clear: None,
                    ..RULES
                }
            ),
            None
        );
    }

    #[test]
    fn nothing_goes_in_mid_air() {
        let both = [
            potion(Brew::FireResistance, true, 0),
            potion(Brew::FireResistance, false, 1),
        ];
        let v = Vitals {
            burning: true,
            ground: false,
            ..well()
        };
        assert_eq!(pick(&both, &v, &RULES), None);
        assert_eq!(pick(&both, &Vitals { wet: true, ..v }, &RULES), Some(1));
    }

    #[test]
    fn an_effect_on_its_way_is_not_thrown_again() {
        let stock = [
            potion(Brew::Strength, true, 0),
            potion(Brew::Speed, true, 1),
        ];
        let v = Vitals {
            enemy: 5.0,
            ..well()
        };
        let mut until = [0; COUNT];
        until[Brew::Strength as usize] = 101;
        assert_eq!(
            choose(&stock, &v, &RULES, &until, 100).map(|x| x.brew),
            Some(Brew::Speed)
        );
        assert_eq!(
            choose(&stock, &v, &RULES, &until, 101).map(|x| x.brew),
            Some(Brew::Strength)
        );
    }

    #[test]
    fn a_refill_takes_what_the_hotbar_has_least_of() {
        let bag = [
            (9, Brew::Speed, true),
            (10, Brew::Healing, false),
            (11, Brew::Healing, true),
        ];
        assert_eq!(next_refill(&bag, &[0; COUNT], 3), Some(11));
        assert_eq!(next_refill(&bag, &[1, 0, 0, 0, 0], 3), Some(9));
        assert_eq!(next_refill(&bag, &[1, 0, 0, 0, 1], 3), Some(11));
        assert_eq!(next_refill(&bag, &[2, 0, 0, 0, 1], 3), None);
        assert_eq!(next_refill(&[], &[0; COUNT], 3), None);
    }

    #[test]
    fn a_refill_only_goes_in_an_empty_slot() {
        let empty = |k: u8| k == 3 || k == 6;
        assert_eq!(refill_slot(None, Some(6), empty), Some(6));
        assert_eq!(refill_slot(None, Some(1), empty), Some(3));
        assert_eq!(refill_slot(None, None, |_| false), None);
        assert_eq!(refill_slot(Some(3), Some(6), empty), Some(3));
        assert_eq!(refill_slot(Some(1), Some(6), empty), None);
    }
}
