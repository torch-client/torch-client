use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use crate::gui::atlas::BANNER_ICON_SLOTS;
use crate::items::dispatch::{ItemState, parse_leaf_key};

#[derive(Clone, Copy, PartialEq)]
enum State {
    Waiting,
    Ready,
    Blank,
}

struct Slot {
    key: String,
    edge: u32,
    look: Option<ItemState>,
    state: State,
    drawn: u32,
}

#[derive(Debug, PartialEq)]
pub struct Pending {
    pub slot: usize,
    pub edge: u32,
    pub key: String,
    pub look: Option<ItemState>,
}

#[derive(Default)]
struct Icons {
    index: HashMap<u32, HashMap<String, usize>>,
    slots: Vec<Slot>,
    overflow: Vec<(u32, String, Option<ItemState>)>,
    frame: u32,
}

impl Icons {
    fn clear(&mut self) {
        self.index.clear();
        self.slots.clear();
        self.overflow.clear();
    }

    fn slot(
        &mut self,
        key: &str,
        edge: u32,
        look: impl FnOnce() -> Option<ItemState>,
    ) -> Option<usize> {
        if let Some(&index) = self.index.get(&edge).and_then(|keys| keys.get(key)) {
            let slot = &mut self.slots[index];
            slot.drawn = self.frame;
            return match slot.state {
                State::Ready => Some(index),
                State::Waiting => self.stand_in(key, edge),
                State::Blank => None,
            };
        }
        if self.slots.len() < BANNER_ICON_SLOTS {
            self.index
                .entry(edge)
                .or_default()
                .insert(key.to_owned(), self.slots.len());
            self.slots.push(Slot {
                key: key.to_owned(),
                edge,
                look: look(),
                state: State::Waiting,
                drawn: self.frame,
            });
        } else if !self
            .overflow
            .iter()
            .any(|(e, waiting, _)| *e == edge && waiting == key)
        {
            self.overflow.push((edge, key.to_owned(), look()));
        }
        self.stand_in(key, edge)
    }

    fn stand_in(&mut self, key: &str, edge: u32) -> Option<usize> {
        let (item, Some(_)) = parse_leaf_key(key) else {
            return None;
        };
        let frame = self.frame;
        let (index, slot) = self
            .slots
            .iter_mut()
            .enumerate()
            .filter(|(_, slot)| {
                slot.state == State::Ready
                    && slot.edge == edge
                    && parse_leaf_key(&slot.key).0 == item
            })
            .min_by_key(|(_, slot)| frame.wrapping_sub(slot.drawn))?;
        slot.drawn = frame;
        Some(index)
    }

    fn take_pending(&mut self, limit: usize) -> Vec<Pending> {
        let frame = self.frame;
        self.frame = frame.wrapping_add(1);
        for (edge, key, look) in std::mem::take(&mut self.overflow) {
            let oldest =
                (0..self.slots.len()).max_by_key(|&i| frame.wrapping_sub(self.slots[i].drawn));
            let Some(index) = oldest.filter(|&i| self.slots[i].drawn != frame) else {
                break;
            };
            let old = &self.slots[index];
            if let Some(keys) = self.index.get_mut(&old.edge) {
                keys.remove(&old.key);
            }
            self.index
                .entry(edge)
                .or_default()
                .insert(key.clone(), index);
            self.slots[index] = Slot {
                key,
                edge,
                look,
                state: State::Waiting,
                drawn: frame,
            };
        }
        self.slots
            .iter()
            .enumerate()
            .filter(|(_, slot)| slot.state == State::Waiting && slot.drawn == frame)
            .take(limit)
            .map(|(index, slot)| Pending {
                slot: index,
                edge: slot.edge,
                key: slot.key.clone(),
                look: slot.look.clone(),
            })
            .collect()
    }

    fn finish(&mut self, index: usize, drew: bool) {
        if let Some(slot) = self.slots.get_mut(index) {
            slot.state = if drew { State::Ready } else { State::Blank };
        }
    }
}

crate::util::global!(fn icons_cell() -> Mutex<Icons>);

fn icons() -> MutexGuard<'static, Icons> {
    match icons_cell().lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn slot(key: &str, edge: u32, look: impl FnOnce() -> Option<ItemState>) -> Option<usize> {
    icons().slot(key, edge, look)
}

pub fn take_pending(limit: usize) -> Vec<Pending> {
    icons().take_pending(limit)
}

pub fn finish(slot: usize, drew: bool) {
    icons().finish(slot, drew);
}

pub fn reset() {
    icons().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(i: usize) -> String {
        format!("carsim:car_{i}")
    }

    fn pending(slot: usize, edge: u32, key: &str) -> Pending {
        Pending {
            slot,
            edge,
            key: key.to_owned(),
            look: None,
        }
    }

    fn frame(icons: &mut Icons, keys: std::ops::Range<usize>) {
        for i in keys {
            icons.slot(&key(i), 16, || None);
        }
        for waiting in icons.take_pending(usize::MAX) {
            icons.finish(waiting.slot, true);
        }
    }

    #[test]
    fn a_waiting_model_draws_the_last_one_of_its_item() {
        let mut icons = Icons::default();
        assert_eq!(icons.slot("a:gun@3", 16, || None), None);
        icons.take_pending(8);
        icons.finish(0, true);
        assert_eq!(icons.slot("a:gun@4#1f", 16, || None), Some(0));
        assert_eq!(
            icons.slot("a:gun@4#1f", 16, || None),
            Some(0),
            "still waiting"
        );
        assert_eq!(icons.slot("a:gun@4", 32, || None), None, "another size");
        assert_eq!(icons.slot("a:guns@4", 16, || None), None, "another item");
        icons.take_pending(8);
        icons.finish(1, true);
        assert_eq!(icons.slot("a:gun@4#1f", 16, || None), Some(1));
    }

    #[test]
    fn a_key_claims_one_slot_and_answers_once_baked() {
        let mut icons = Icons::default();
        assert_eq!(icons.slot("red_banner!creeper.15", 16, || None), None);
        assert_eq!(icons.slot("red_banner!creeper.15", 16, || None), None);
        assert_eq!(
            icons.take_pending(8),
            [pending(0, 16, "red_banner!creeper.15")]
        );
        assert_eq!(icons.slot("red_banner!creeper.15", 16, || None), None);
        icons.finish(0, true);
        assert_eq!(icons.slot("red_banner!creeper.15", 16, || None), Some(0));
    }

    #[test]
    fn a_blank_bake_is_not_retried() {
        let mut icons = Icons::default();
        icons.slot("a:b", 16, || None);
        icons.take_pending(8);
        icons.finish(0, false);
        assert_eq!(icons.slot("a:b", 16, || None), None);
        assert!(icons.take_pending(8).is_empty());
    }

    #[test]
    fn bakes_past_the_limit_wait_for_the_next_frame() {
        let mut icons = Icons::default();
        for baked in 0..3 {
            for i in 0..3 {
                icons.slot(&key(i), 16, || None);
            }
            assert_eq!(icons.take_pending(1), [pending(baked, 16, &key(baked))]);
            icons.finish(baked, true);
        }
    }

    #[test]
    fn a_slot_drawn_this_frame_is_never_recycled() {
        let mut icons = Icons::default();
        let last = BANNER_ICON_SLOTS;
        frame(&mut icons, 0..last + 1);
        assert!(!icons.index[&16].contains_key(&key(last)));

        frame(&mut icons, 1..last + 1);
        assert_eq!(icons.slot(&key(last), 16, || None), Some(0));
        assert_eq!(icons.index[&16].len(), last);
    }

    #[test]
    fn two_sizes_in_one_frame_keep_a_slot_each() {
        let mut icons = Icons::default();
        frame(&mut icons, 0..1);
        assert_eq!(icons.slot(&key(0), 16, || None), Some(0));
        assert_eq!(icons.slot(&key(0), 32, || None), None);
        assert_eq!(icons.take_pending(8), [pending(1, 32, &key(0))]);
        icons.finish(1, true);
        assert_eq!(icons.slot(&key(0), 16, || None), Some(0));
        assert_eq!(icons.slot(&key(0), 32, || None), Some(1));
    }
}
