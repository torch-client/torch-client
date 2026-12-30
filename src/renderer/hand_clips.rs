#![cfg_attr(not(lua_mods), allow(dead_code))]

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::entities::living::{SwingAnimation, SwingKind};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    pub t: f32,
    pub pos: [f32; 3],
    pub rot: [f32; 3],
}

#[derive(Debug)]
pub struct Clip {
    id: u8,
    duration: Option<i32>,
    keys: Vec<Key>,
}

impl Clip {
    pub fn new(duration: Option<i32>, keys: Vec<Key>) -> Clip {
        static NEXT: AtomicU8 = AtomicU8::new(0);
        Clip {
            id: NEXT.fetch_add(1, Relaxed),
            duration,
            keys,
        }
    }

    fn at(&self, t: f32) -> ([f32; 3], [f32; 3]) {
        let after = self.keys.partition_point(|k| k.t <= t);
        let a = self.keys[after.saturating_sub(1)];
        let b = self.keys[after.min(self.keys.len() - 1)];
        let span = b.t - a.t;
        let f = if span > 0.0 {
            ((t - a.t) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mix = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f);
        (mix(a.pos, b.pos), mix(a.rot, b.rot))
    }
}

struct Store {
    bound: Vec<(usize, Arc<Clip>)>,
    playing: [Option<Arc<Clip>>; 2],
}

static STORE: Mutex<Store> = Mutex::new(Store {
    bound: Vec::new(),
    playing: [None, None],
});
static BOUND: AtomicBool = AtomicBool::new(false);

fn store() -> MutexGuard<'static, Store> {
    STORE.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn bind(owner: usize, clip: Option<Arc<Clip>>) {
    let mut s = store();
    s.bound.retain(|(o, _)| *o != owner);
    s.bound.extend(clip.map(|c| (owner, c)));
    BOUND.store(!s.bound.is_empty(), Relaxed);
}

pub fn clear() {
    let mut s = store();
    s.bound.clear();
    s.playing = [None, None];
    BOUND.store(false, Relaxed);
}

pub fn attack(animation: SwingAnimation, poses: impl FnOnce() -> bool) -> SwingAnimation {
    if !BOUND.load(Relaxed) || animation.kind != SwingKind::Whack || !poses() {
        return animation;
    }
    match store().bound.last() {
        Some((_, clip)) => SwingAnimation {
            kind: SwingKind::Clip(clip.id),
            duration: clip.duration.unwrap_or(animation.duration),
        },
        None => animation,
    }
}

pub fn started(id: u8) {
    let mut s = store();
    let Some(clip) = s
        .bound
        .iter()
        .rev()
        .find(|(_, c)| c.id == id)
        .map(|(_, c)| c.clone())
    else {
        return;
    };
    if s.playing[0].as_ref().is_some_and(|c| Arc::ptr_eq(c, &clip)) {
        return;
    }
    s.playing[1] = s.playing[0].take();
    s.playing[0] = Some(clip);
}

pub fn sample(id: u8, t: f32) -> Option<([f32; 3], [f32; 3])> {
    store()
        .playing
        .iter()
        .flatten()
        .find(|c| c.id == id)
        .map(|c| c.at(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clip_runs_straight_between_keys_and_holds_its_ends() {
        let key = |t, x| Key {
            t,
            pos: [x, 0.0, 0.0],
            rot: [0.0, x * 10.0, 0.0],
        };
        let clip = Clip::new(None, vec![key(0.25, 1.0), key(0.5, 3.0), key(0.75, 0.0)]);
        let x = |t| clip.at(t).0[0];
        assert_eq!(
            [x(0.0), x(0.25), x(0.375), x(0.5), x(0.75), x(1.0)],
            [1.0, 1.0, 2.0, 3.0, 0.0, 0.0]
        );
        assert_eq!(clip.at(0.375).1, [0.0, 20.0, 0.0]);
    }
}
