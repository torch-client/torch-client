use std::sync::Arc;

use azalea::entity::{EntityDataItem, EntityDataValue};

use super::state::DisplayPose;
use crate::util::mth::lerp_int;

#[derive(Clone, Copy, Debug)]
struct Data {
    start_delta: i32,
    duration: i32,
    pos_rot_duration: i32,
    eased: Eased,
}

#[derive(Clone, Copy, Debug)]
struct Eased {
    pose: DisplayPose,
    background: u32,
    opacity: i8,
}

#[derive(Clone, Debug)]
pub(crate) struct Synced {
    data: Data,
    start_tick: bool,
    duration: bool,
    render_state: bool,
}

mod index {
    pub const START_DELTA: u8 = 8;
    pub const DURATION: u8 = 9;
    pub const POS_ROT_DURATION: u8 = 10;
    pub const TRANSLATION: u8 = 11;
    pub const SCALE: u8 = 12;
    pub const LEFT_ROTATION: u8 = 13;
    pub const RIGHT_ROTATION: u8 = 14;
    pub const BRIGHTNESS: u8 = 16;
    pub const SHADOW_RADIUS: u8 = 18;
    pub const SHADOW_STRENGTH: u8 = 19;
    pub const SUBCLASS: u8 = 23;
    pub const BACKGROUND: u8 = 25;
    pub const OPACITY: u8 = 26;
}

impl Synced {
    pub(crate) fn new() -> Synced {
        Synced {
            data: Data {
                start_delta: 0,
                duration: 0,
                pos_rot_duration: 0,
                eased: Eased {
                    pose: DisplayPose::default(),
                    background: 0x4000_0000,
                    opacity: -1,
                },
            },
            start_tick: false,
            duration: false,
            render_state: false,
        }
    }

    pub(crate) fn pos_rot_duration(&self) -> i32 {
        self.data.pos_rot_duration
    }

    pub(crate) fn take(&mut self, index: u8, value: &EntityDataValue) -> bool {
        use EntityDataValue as V;
        let eased = &mut self.data.eased;
        match (index, value) {
            (index::START_DELTA, V::Int(v)) => {
                self.data.start_delta = *v;
                self.start_tick = true;
            }
            (index::DURATION, V::Int(v)) => {
                self.data.duration = *v;
                self.duration = true;
            }
            (index::POS_ROT_DURATION, V::Int(v)) => {
                self.data.pos_rot_duration = *v;
                return true;
            }
            (index::TRANSLATION, V::Vector3(v)) => eased.pose.translation = [v.x, v.y, v.z],
            (index::SCALE, V::Vector3(v)) => eased.pose.scale = [v.x, v.y, v.z],
            (index::LEFT_ROTATION, V::Quaternion(q)) => {
                eased.pose.left_rotation = [q.x, q.y, q.z, q.w]
            }
            (index::RIGHT_ROTATION, V::Quaternion(q)) => {
                eased.pose.right_rotation = [q.x, q.y, q.z, q.w]
            }
            (index::BACKGROUND, V::Int(v)) => eased.background = *v as u32,
            (index::OPACITY, V::Byte(v)) => eased.opacity = *v as i8,
            _ => {}
        }
        self.render_state |= matches!(
            index,
            index::TRANSLATION..=index::BRIGHTNESS
                | index::SHADOW_RADIUS
                | index::SHADOW_STRENGTH
                | index::SUBCLASS..
        );
        false
    }
}

pub(crate) fn only_moves(items: &[EntityDataItem]) -> bool {
    items
        .iter()
        .all(|item| matches!(item.index, index::START_DELTA..=index::RIGHT_ROTATION))
}

#[derive(Clone, Debug)]
pub struct RenderState {
    previous: Option<Eased>,
    current: Eased,
}

impl RenderState {
    pub fn pose(&self, progress: f32) -> DisplayPose {
        match &self.previous {
            Some(previous) if progress < 1.0 => previous.pose.slerp(&self.current.pose, progress),
            _ => self.current.pose,
        }
    }

    pub(crate) fn eases(&self) -> bool {
        self.previous.is_some()
    }

    pub fn text(&self, progress: f32) -> (u32, u8) {
        let current = &self.current;
        let Some(previous) = &self.previous else {
            return (current.background, current.opacity as u8);
        };
        let from = previous.background.to_be_bytes();
        let to = current.background.to_be_bytes();
        let argb: [u8; 4] =
            std::array::from_fn(|i| lerp_int(progress, i32::from(from[i]), i32::from(to[i])) as u8);
        let opacity = lerp_int(
            progress,
            i32::from(previous.opacity),
            i32::from(current.opacity),
        );
        (u32::from_be_bytes(argb), opacity as u8)
    }

    fn at(&self, progress: f32) -> Eased {
        let (background, opacity) = self.text(progress);
        Eased {
            pose: self.pose(progress),
            background,
            opacity: opacity as i8,
        }
    }
}

#[derive(Clone, Debug)]
pub struct DisplayAnim {
    tick_count: i32,
    start_tick: i64,
    duration: i32,
    last_progress: f32,
    state: Option<Arc<RenderState>>,
}

impl DisplayAnim {
    pub(crate) fn new() -> DisplayAnim {
        DisplayAnim {
            tick_count: 0,
            start_tick: i64::from(i32::MIN),
            duration: 0,
            last_progress: 0.0,
            state: None,
        }
    }

    fn tick(&mut self, synced: &mut Synced) {
        let first = self.state.is_none();
        let pending = synced.start_tick || synced.duration || synced.render_state;
        if pending && self.duration > 0 {
            self.last_progress = self.progress(1.0);
        }
        self.tick_count = self.tick_count.wrapping_add(1);
        if !pending && !first {
            return;
        }

        let data = synced.data;
        if std::mem::take(&mut synced.start_tick) {
            self.start_tick = i64::from(self.tick_count.wrapping_add(data.start_delta));
        }
        if std::mem::take(&mut synced.duration) || first {
            self.duration = data.duration;
        }
        if std::mem::take(&mut synced.render_state) || first {
            let previous = self
                .state
                .as_ref()
                .filter(|_| self.duration != 0)
                .map(|state| state.at(self.last_progress));
            self.state = Some(Arc::new(RenderState {
                previous,
                current: data.eased,
            }));
        }
    }

    fn progress(&self, partial: f32) -> f32 {
        if self.duration <= 0 {
            return 1.0;
        }
        let since = (i64::from(self.tick_count) - self.start_tick) as f32;
        ((since + partial) / self.duration as f32).clamp(0.0, 1.0)
    }

    pub(crate) fn render_state(&self, partial: f32) -> Option<(&Arc<RenderState>, f32)> {
        Some((self.state.as_ref()?, self.progress(partial)))
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Tracked {
    synced: Synced,
    anim: DisplayAnim,
    clock: u32,
}

impl Tracked {
    pub(crate) fn new(clock: u32) -> Tracked {
        Tracked {
            synced: Synced::new(),
            anim: DisplayAnim::new(),
            clock,
        }
    }

    pub(crate) fn pos_rot_duration(&self) -> i32 {
        self.synced.pos_rot_duration()
    }

    pub(crate) fn data(&mut self, items: &[EntityDataItem], clock: u32) -> Option<i32> {
        let missed = clock.wrapping_sub(self.clock);
        if missed > 0 {
            self.advance(missed, clock);
        }
        let mut resized = false;
        for item in items {
            resized |= self.synced.take(item.index, &item.value);
        }
        resized.then(|| self.pos_rot_duration())
    }

    pub(crate) fn tick(&mut self, clock: u32) {
        self.advance(clock.wrapping_sub(self.clock).max(1), clock);
    }

    fn advance(&mut self, ticks: u32, clock: u32) {
        self.anim.tick(&mut self.synced);
        self.anim.tick_count = self.anim.tick_count.wrapping_add((ticks - 1) as i32);
        self.clock = clock;
    }

    pub(crate) fn anim(&self) -> &DisplayAnim {
        &self.anim
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azalea_core::position::Vec3f32;

    fn translate(synced: &mut Synced, x: f32) {
        synced.take(
            index::TRANSLATION,
            &EntityDataValue::Vector3(Vec3f32 { x, y: 0.0, z: 0.0 }),
        );
    }

    fn restart(synced: &mut Synced, delta: i32, duration: i32) {
        synced.take(index::START_DELTA, &EntityDataValue::Int(delta));
        synced.take(index::DURATION, &EntityDataValue::Int(duration));
    }

    fn x(anim: &DisplayAnim, partial: f32) -> f32 {
        let (state, progress) = anim.render_state(partial).expect("ticked");
        state.pose(progress).translation[0]
    }

    fn assert_near(a: f32, b: f32) {
        assert!((a - b).abs() < 1.0e-5, "{a} is not {b}");
    }

    #[test]
    fn a_new_transformation_eases_over_the_duration() {
        let (mut synced, mut anim) = (Synced::new(), DisplayAnim::new());
        translate(&mut synced, 1.0);
        restart(&mut synced, 0, 2);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.0), 1.0);
        translate(&mut synced, 3.0);
        restart(&mut synced, 0, 2);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.0), 1.0);
        assert_near(x(&anim, 0.5), 1.5);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.5), 2.5);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.0), 3.0);
        assert_near(x(&anim, 1.0), 3.0);
    }

    #[test]
    fn a_restart_mid_ease_goes_on_from_the_drawn_pose() {
        let (mut synced, mut anim) = (Synced::new(), DisplayAnim::new());
        anim.tick(&mut synced);
        translate(&mut synced, 4.0);
        restart(&mut synced, 0, 4);
        anim.tick(&mut synced);
        assert_near(x(&anim, 1.0), 1.0);
        translate(&mut synced, 5.0);
        restart(&mut synced, 0, 4);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.0), 1.0);
        assert_near(x(&anim, 1.0), 2.0);
    }

    #[test]
    fn a_delay_holds_the_previous_pose() {
        let (mut synced, mut anim) = (Synced::new(), DisplayAnim::new());
        anim.tick(&mut synced);
        translate(&mut synced, 1.0);
        restart(&mut synced, 2, 1);
        anim.tick(&mut synced);
        assert_near(x(&anim, 1.0), 0.0);
        anim.tick(&mut synced);
        assert_near(x(&anim, 1.0), 0.0);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.5), 0.5);
    }

    fn packet(x: f32, delta: i32, duration: i32) -> Vec<EntityDataItem> {
        let item = |index, value| EntityDataItem { index, value };
        vec![
            item(index::START_DELTA, EntityDataValue::Int(delta)),
            item(index::DURATION, EntityDataValue::Int(duration)),
            item(
                index::TRANSLATION,
                EntityDataValue::Vector3(Vec3f32 { x, y: 0.0, z: 0.0 }),
            ),
        ]
    }

    #[test]
    fn a_display_out_of_the_feed_keeps_its_ease() {
        let (mut near, mut away) = (Tracked::new(0), Tracked::new(0));
        for clock in 0..20 {
            let sent = match clock {
                0 => Some(packet(1.0, 0, 0)),
                3 => Some(packet(9.0, 0, 8)),
                7 => Some(packet(-3.0, 1, 10)),
                _ => None,
            };
            if let Some(items) = sent {
                near.data(&items, clock);
                away.data(&items, clock);
            }
            near.tick(clock + 1);
            if clock == 0 || clock == 5 || clock >= 12 {
                away.tick(clock + 1);
                assert_near(x(near.anim(), 0.5), x(away.anim(), 0.5));
            }
        }
        assert_near(x(away.anim(), 0.0), -3.0);
    }

    #[test]
    fn a_display_returns_mid_ease() {
        let mut away = Tracked::new(0);
        away.tick(1);
        away.data(&packet(10.0, 0, 10), 1);
        away.tick(6);
        assert_near(x(away.anim(), 0.0), 4.0);
    }

    #[test]
    fn a_tick_in_a_frozen_world_still_counts() {
        let mut ridden = Tracked::new(0);
        ridden.tick(0);
        ridden.data(&packet(4.0, 0, 4), 0);
        ridden.tick(0);
        ridden.tick(0);
        assert_near(x(ridden.anim(), 0.0), 1.0);
    }

    #[test]
    fn no_duration_steps_and_the_initial_start_is_long_past() {
        let (mut synced, mut anim) = (Synced::new(), DisplayAnim::new());
        anim.tick(&mut synced);
        translate(&mut synced, 7.0);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.0), 7.0);
        synced.take(index::DURATION, &EntityDataValue::Int(i32::MAX));
        translate(&mut synced, 8.0);
        anim.tick(&mut synced);
        assert_near(x(&anim, 0.0), 8.0);
    }

    #[test]
    fn the_text_fields_ease_as_vanilla_types() {
        let (mut synced, mut anim) = (Synced::new(), DisplayAnim::new());
        synced.take(index::BACKGROUND, &EntityDataValue::Int(0));
        synced.take(index::OPACITY, &EntityDataValue::Byte(0));
        anim.tick(&mut synced);
        synced.take(
            index::BACKGROUND,
            &EntityDataValue::Int(0xFF80_4000_u32 as i32),
        );
        synced.take(index::OPACITY, &EntityDataValue::Byte(0xFF));
        restart(&mut synced, 0, 2);
        anim.tick(&mut synced);
        let (state, progress) = anim.render_state(1.0).expect("ticked");
        assert_eq!(progress, 0.5);
        assert_eq!(state.text(progress), (0x7F40_2000, 0xFF));
        assert_eq!(state.text(0.0), (0, 0));
        assert_eq!(state.text(1.0), (0xFF80_4000, 0xFF));
    }

    #[test]
    fn only_render_fields_ask_for_a_new_state() {
        let mut synced = Synced::new();
        assert!(synced.take(index::POS_ROT_DURATION, &EntityDataValue::Int(3)));
        assert_eq!(synced.pos_rot_duration(), 3);
        assert!(!synced.take(20, &EntityDataValue::Float(1.0)));
        assert!(!synced.render_state && !synced.start_tick && !synced.duration);
        assert!(!synced.take(index::BRIGHTNESS, &EntityDataValue::Int(0)));
        assert!(synced.render_state);
    }
}
