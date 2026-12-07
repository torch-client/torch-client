use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use azalea::Client;
use azalea::entity::Position;
use azalea::entity::inventory::Inventory;
use azalea_registry::builtin::{EntityKind, ItemKind};

use super::super::chat_math::{RED, say};
use crate::session::SharedMutex;
use crate::text::WHITE;

const OWN_THROW: f64 = 4.0;

const MIN_PATH: f64 = 1.0;

const MIN_SINE: f64 = 0.02;

static ARMED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct Watch {
    flying: HashMap<i32, ([f64; 2], [f64; 2])>,
    first: Option<([f64; 2], [f64; 2])>,
}

static WATCH: Mutex<Option<Watch>> = Mutex::new(None);

pub(super) fn in_hotbar(bot: &Client) -> bool {
    let Ok(inv) = bot.component::<Inventory>() else {
        return false;
    };
    let menu = &inv.inventory_menu;
    menu.hotbar_slots_range()
        .any(|i| menu.slot(i).is_some_and(|s| s.kind() == ItemKind::EnderEye))
}

pub(super) fn arm() {
    *WATCH.lock().unwrap_or_else(PoisonError::into_inner) = Some(Watch::default());
    ARMED.store(true, Relaxed);
}

pub(super) fn cancel() -> bool {
    *WATCH.lock().unwrap_or_else(PoisonError::into_inner) = None;
    ARMED.swap(false, Relaxed)
}

pub(super) fn tick(bot: &Client, shared: &SharedMutex) -> bool {
    if !ARMED.load(Relaxed) {
        return false;
    }
    let Ok(me) = bot.position() else { return true };
    let mut seen: Vec<(i32, [f64; 2])> = Vec::new();
    crate::modules::nearby::each(bot, |e| {
        if e.kind == EntityKind::EyeOfEnder
            && let Some(p) = e.world.get::<Position>(e.entity)
        {
            seen.push((e.id, [p.x, p.z]));
        }
    });

    let mut guard = WATCH.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(w) = guard.as_mut() else {
        return false;
    };
    for &(id, at) in &seen {
        match w.flying.get_mut(&id) {
            Some(path) => path.1 = at,
            None => {
                if (at[0] - me.x).hypot(at[1] - me.z) <= OWN_THROW {
                    w.flying.insert(id, (at, at));
                }
            }
        }
    }
    let ended: Vec<i32> = w
        .flying
        .keys()
        .copied()
        .filter(|id| !seen.iter().any(|(s, _)| s == id))
        .collect();
    for id in ended {
        let Some(path) = w.flying.remove(&id) else {
            continue;
        };
        if len(sub(path.1, path.0)) < MIN_PATH {
            continue;
        }
        let Some(first) = w.first else {
            w.first = Some(path);
            say(
                shared,
                WHITE,
                crate::lang::tr!("commands.locate.first_saved"),
            );
            continue;
        };
        *guard = None;
        ARMED.store(false, Relaxed);
        drop(guard);
        match crossing(first, path) {
            Some([x, z]) => {
                let head = crate::lang::tr!("commands.locate.stronghold_roughly").to_string();
                super::located_with(
                    shared,
                    head,
                    [x.round() as i32, 0, z.round() as i32],
                    false,
                    None,
                );
            }
            None => {
                say(shared, RED, crate::lang::tr!("commands.locate.parallel"));
            }
        }
        return false;
    }
    true
}

fn sub(a: [f64; 2], b: [f64; 2]) -> [f64; 2] {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(a: [f64; 2]) -> f64 {
    a[0].hypot(a[1])
}

fn cross(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn crossing(a: ([f64; 2], [f64; 2]), b: ([f64; 2], [f64; 2])) -> Option<[f64; 2]> {
    let da = sub(a.1, a.0);
    let db = sub(b.1, b.0);
    let denom = cross(da, db);
    if denom.abs() < MIN_SINE * len(da) * len(db) {
        return None;
    }
    let t = cross(sub(b.0, a.0), db) / denom;
    let p = [a.0[0] + da[0] * t, a.0[1] + da[1] * t];
    p.iter().all(|v| v.is_finite()).then_some(p)
}

#[cfg(test)]
mod tests {
    use super::crossing;

    #[test]
    fn two_paths_cross_at_the_target() {
        let target = [1000.0, -500.0];
        let from_a = [0.0, 0.0];
        let from_b = [200.0, 300.0];
        let toward = |from: [f64; 2]| {
            let d = [target[0] - from[0], target[1] - from[1]];
            let l = d[0].hypot(d[1]);
            (from, [from[0] + d[0] / l * 12.0, from[1] + d[1] / l * 12.0])
        };
        let p = crossing(toward(from_a), toward(from_b)).unwrap();
        assert!((p[0] - target[0]).abs() < 1e-6 && (p[1] - target[1]).abs() < 1e-6);
    }

    #[test]
    fn parallel_paths_give_nothing() {
        assert!(crossing(([0.0, 0.0], [10.0, 0.0]), ([0.0, 5.0], [10.0, 5.0])).is_none());
    }
}
