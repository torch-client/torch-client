use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::Physics;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::FallFlying;
use azalea_inventory::ItemStack;
use azalea_inventory::components::{EquipmentSlot, Equippable};
use azalea_registry::builtin::ItemKind;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;

use super::auto_totem::{Landing, landing};
use super::feedback::Feedback;
use super::hotbar::Restore;
use super::lead::Track;
use super::registry::{Id, auto_mace, elytra_swap as setting};
use super::sent::box_distance;
use super::throws::Armed;
use super::{Edge, Phase, Store, delay_ticks, store};
use crate::gui::keybinds::Bound;
use crate::play::elytra::can_glide_using;
use crate::play::interaction::is_using_item;
use crate::session::{Gamemode, SharedMutex};
use crate::util::fall::airborne_path;

const HORIZON: usize = 30;
const SURE: f64 = 1.0;
const SLACK: f64 = 0.5;
const GROWS: f64 = 0.05;
const EYE: f64 = 1.62;
const LAUNCH: f64 = 0.9;
const FALLING: f64 = -0.5;
const LANDED: i64 = 3;
const TIMEOUT: i64 = 10;
const ANSWER: i64 = 10;

static EDGE: Edge = Edge::new(Id::ElytraSwap);

static PRESSED: AtomicBool = AtomicBool::new(false);
static BUSY: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

#[derive(Clone, Copy, PartialEq)]
enum Wear {
    Armour,
    Elytra,
}

struct Job {
    to: Wear,
    armed: Armed,
    started: i64,
}

struct Run {
    job: Option<Job>,
    restore: Option<Restore>,
    sent: Option<(Wear, i64)>,
    flew: bool,
    ground: Option<i64>,
    tracks: Vec<Track>,
    miss: Option<(i32, f64)>,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        restore: None,
        sent: None,
        flew: false,
        ground: None,
        tracks: Vec::new(),
        miss: None,
        feedback: Feedback::NEW,
    };
}

struct Kit {
    selected: u8,
    glider: bool,
    armour: Option<u8>,
    elytra: Option<u8>,
    mace: bool,
}

impl Kit {
    fn read(bot: &Client) -> Option<Kit> {
        let inv = bot.component::<Inventory>().ok()?;
        let menu = &inv.inventory_menu;
        let first = *menu.hotbar_slots_range().start();
        let find = |fits: &dyn Fn(&ItemStack) -> bool| {
            (0..9u8).find(|&i| menu.slot(first + usize::from(i)).is_some_and(fits))
        };
        let glides = |stack: &ItemStack| can_glide_using(stack, EquipmentSlot::Chest);
        let chest = |stack: &ItemStack| {
            stack
                .get_component::<Equippable>()
                .is_some_and(|e| e.slot == EquipmentSlot::Chest && e.swappable)
        };
        Some(Kit {
            selected: inv.selected_hotbar_slot,
            glider: inv.get_equipment(EquipmentSlot::Chest).is_some_and(glides),
            armour: find(&|st| chest(st) && st.kind() != ItemKind::Elytra && !glides(st)),
            elytra: find(&glides),
            mace: find(&|st| st.is_present() && st.kind() == ItemKind::Mace).is_some(),
        })
    }
}

pub fn enabled() -> bool {
    store().enabled(Id::ElytraSwap)
}

pub fn busy() -> bool {
    BUSY.load(Relaxed)
}

pub fn poll_key(keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>) {
    if !enabled() {
        return;
    }
    let pressed = match store().key(setting::KEY) {
        Bound::Unbound => false,
        Bound::Key(code) => keys.just_pressed(code),
        Bound::Mouse(button) => buttons.just_pressed(button),
    };
    if pressed {
        PRESSED.store(true, Relaxed);
    }
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            if let Some(r) = run.restore {
                r.put_back(bot);
            }
            BUSY.store(false, Relaxed);
            return;
        }
        Phase::Started => {
            *RUN.lock().unwrap() = Run::IDLE;
            PRESSED.store(false, Relaxed);
        }
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let pressed = PRESSED.swap(false, Relaxed);
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    if run.job.is_none() {
        run.job = decide(bot, shared, s, run, pressed, now);
    }
    if let Some(job) = run.job.take() {
        run.job = step(bot, shared, run, job, now);
    }
    if run.job.is_none() && !is_using_item() {
        Restore::release(&mut run.restore, bot, now, true);
    }
    BUSY.store(run.job.is_some() || run.restore.is_some(), Relaxed);
}

fn allowed(bot: &Client, shared: &SharedMutex) -> bool {
    let free = {
        let st = shared.lock().unwrap();
        !super::hands_off(&st)
            && matches!(
                st.session.gamemode,
                Gamemode::Survival | Gamemode::Adventure
            )
            && !st.session.flying
    };
    free && !super::freecam::active()
        && !is_using_item()
        && crate::client::tracking::local_vehicle_id().is_none()
        && !super::eats(bot, shared)
}

fn decide(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    run: &mut Run,
    pressed: bool,
    now: i64,
) -> Option<Job> {
    let kit = Kit::read(bot)?;
    let (vel, on_ground) = bot
        .component::<Physics>()
        .ok()
        .map(|p| (p.velocity, p.on_ground()))?;
    let gliding = bot.component::<FallFlying>().is_ok_and(|f| **f);
    run.flew = kit.glider && (run.flew || gliding);
    run.ground = if on_ground {
        run.ground.or(Some(now))
    } else {
        None
    };
    if run
        .sent
        .is_some_and(|(to, until)| kit.glider == (to == Wear::Elytra) || now >= until)
    {
        run.sent = None;
    }
    if !kit.glider || on_ground {
        run.tracks.clear();
        run.miss = None;
    }
    if run.sent.is_some()
        || run.restore.is_some()
        || super::throws::busy()
        || super::auto_mace::swinging()
    {
        return None;
    }

    let feedback = s.flag(setting::FEEDBACK);
    let (to, slot) = if pressed {
        let (to, slot) = if kit.glider {
            (Wear::Armour, kit.armour)
        } else {
            (Wear::Elytra, kit.elytra)
        };
        if slot.is_none() && feedback {
            let line = if to == Wear::Armour {
                crate::lang::tr!("modmsg.elytra_swap.no_armour")
            } else {
                crate::lang::tr!("modmsg.elytra_swap.no_elytra")
            };
            run.feedback.event(shared, now, line);
        }
        (to, slot?)
    } else if kit.glider {
        let slot = kit.armour?;
        let landed =
            s.flag(setting::LAND) && run.flew && run.ground.is_some_and(|at| now - at >= LANDED);
        let falls = !on_ground && (gliding || vel.y < FALLING);
        let drops = !landed
            && s.flag(setting::DROP)
            && kit.mace
            && falls
            && plan(bot, s, run, [vel.x, vel.y, vel.z], gliding);
        if !landed && !drops {
            return None;
        }
        (Wear::Armour, slot)
    } else {
        if !s.flag(setting::RISE) || on_ground || vel.y < LAUNCH {
            return None;
        }
        (Wear::Elytra, kit.elytra?)
    };
    if !allowed(bot, shared) {
        return None;
    }
    if to == Wear::Armour && !pressed && !on_ground && feedback {
        run.feedback
            .event(shared, now, crate::lang::tr!("modmsg.elytra_swap.drop"));
    }
    let switch = delay_ticks(s.range(setting::SWITCH));
    let armed = Armed::take(&mut run.restore, bot, kit.selected, Some(slot), switch, now);
    Some(Job {
        to,
        armed,
        started: now,
    })
}

fn step(bot: &Client, shared: &SharedMutex, run: &mut Run, job: Job, now: i64) -> Option<Job> {
    if now > job.started + TIMEOUT || job.armed.lost(bot) || !allowed(bot, shared) {
        return None;
    }
    if now < job.armed.ready {
        return Some(job);
    }
    if job.armed.throw(bot, shared) {
        run.sent = Some((job.to, now + super::auto_web::ping_ticks(bot) + ANSWER));
        run.flew = false;
        run.tracks.clear();
        run.miss = None;
    }
    None
}

fn plan(bot: &Client, s: &Store, run: &mut Run, vel: [f64; 3], gliding: bool) -> bool {
    let Ok(feet) = bot.position() else {
        return false;
    };
    let wait = if gliding {
        super::auto_web::ping_ticks(bot) as usize + 1
    } else {
        0
    };
    let ahead = wait as f64;
    let start = azalea::Vec3 {
        x: feet.x + vel[0] * ahead,
        y: feet.y + vel[1] * ahead,
        z: feet.z + vel[2] * ahead,
    };
    let floor = match landing(bot, start) {
        Landing::Ground(drop) | Landing::Fluid(drop) => Some(start.y - drop),
        Landing::None => None,
    };
    let path = airborne_path([start.x, start.y, start.z], vel, floor, HORIZON);
    let min_drop = s.num(setting::MIN_DROP) as f64;
    let reach = s.num(auto_mace::RANGE) as f64 - SLACK;

    let mut best: Option<(i32, f64)> = None;
    let mut tracks = Vec::with_capacity(run.tracks.len());
    super::nearby::each(bot, |e| {
        if !e.health.is_some_and(|h| h > 0.0)
            || !super::entities::kind_enabled(e.kind)
            || e.protected()
        {
            return;
        }
        let b = &e.physics.bounding_box;
        let (min, max) = ([b.min.x, b.min.y, b.min.z], [b.max.x, b.max.y, b.max.z]);
        let at = [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5];
        let track = match run.tracks.iter().find(|t| t.id == e.id) {
            Some(track) => track.then(at),
            None => Track::new(e.id, at),
        };
        tracks.push(track);
        let mut speed = track.speed();
        if !e.world.get::<FallFlying>(e.entity).is_some_and(|f| **f) {
            speed[1] = 0.0;
        }
        let miss = nearest(&path, wait, min_drop, min, max, speed);
        if let Some(miss) = miss
            && best.is_none_or(|(_, m)| miss < m)
        {
            best = Some((e.id, miss));
        }
    });
    run.tracks = tracks;

    let last = std::mem::replace(&mut run.miss, best);
    best.is_some_and(|(id, miss)| {
        let leaving = last.is_some_and(|(before, m)| before == id && miss > m + GROWS);
        miss <= reach && (miss <= SURE || leaving)
    })
}

fn nearest(
    path: &[[f64; 3]],
    wait: usize,
    min_drop: f64,
    min: [f64; 3],
    max: [f64; 3],
    speed: [f64; 3],
) -> Option<f64> {
    let top = path.first()?[1];
    path.iter()
        .enumerate()
        .filter(|(_, p)| top - p[1] >= min_drop)
        .map(|(k, p)| {
            let t = (wait + k) as f64;
            let moved = |b: [f64; 3]| std::array::from_fn(|i| b[i] + speed[i] * t);
            box_distance([p[0], p[1] + EYE, p[2]], moved(min), moved(max))
        })
        .min_by(f64::total_cmp)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: [f64; 3] = [-0.3, 0.0, -0.3];
    const MAX: [f64; 3] = [0.3, 1.8, 0.3];

    #[test]
    fn a_fall_over_a_target_passes_it() {
        let path = airborne_path([0.0, 12.0, 0.0], [0.0; 3], Some(0.0), HORIZON);
        assert!(nearest(&path, 0, 5.0, MIN, MAX, [0.0; 3]).is_some_and(|d| d < SURE));
        assert!(nearest(&path, 0, 20.0, MIN, MAX, [0.0; 3]).is_none());
    }

    #[test]
    fn a_target_that_runs_is_missed() {
        let path = airborne_path([0.0, 12.0, 0.0], [0.0; 3], Some(0.0), HORIZON);
        assert!(nearest(&path, 4, 5.0, MIN, MAX, [0.28, 0.0, 0.0]).is_some_and(|d| d > 3.0));
    }
}
