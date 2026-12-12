use azalea_core::position::Vec3;
use azalea_protocol::packets::game::c_entity_position_sync::PositionPath;

use crate::util::mth::{lerp, lerp_f64, rot_lerp, rot_lerp_f64};

pub const DEFAULT_INTERPOLATION_STEPS: i32 = 3;

const MIN_DELTA_SQR: f64 = 9.999999747378752E-6;

const STEP_CAPACITY: usize = 8;

fn lerp_d(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

fn same_position(a: [f64; 3], b: [f64; 3]) -> bool {
    a.iter().zip(b.iter()).all(|(x, y)| x.total_cmp(y).is_eq())
}

pub fn relative_tick_speed(tickrate: f32) -> f32 {
    if tickrate > 20.0 {
        tickrate / 20.0
    } else {
        1.0
    }
}

pub fn set_y_rot(field: &mut f32, y_rot: f32) {
    if y_rot.is_finite() {
        *field = y_rot;
    }
}

pub fn set_x_rot(field: &mut f32, x_rot: f32) {
    if x_rot.is_finite() {
        *field = (x_rot % 360.0).clamp(-90.0, 90.0);
    }
}

pub struct Target<'a> {
    pub pos: &'a mut [f64; 3],
    pub y_rot: &'a mut f32,
    pub x_rot: &'a mut f32,
}

impl Target<'_> {
    fn set_rot(&mut self, y_rot: f32, x_rot: f32) {
        set_y_rot(self.y_rot, y_rot % 360.0);
        set_x_rot(self.x_rot, x_rot % 360.0);
    }

    fn stored(&self) -> PosRot {
        PosRot {
            pos: *self.pos,
            y_rot: *self.y_rot,
            x_rot: *self.x_rot,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct PosRot {
    pos: [f64; 3],
    y_rot: f32,
    x_rot: f32,
}

impl PosRot {
    fn is(&self, pos: [f64; 3], y_rot: f32, x_rot: f32) -> bool {
        self.y_rot == y_rot && self.x_rot == x_rot && same_position(self.pos, pos)
    }

    fn add_delta(&mut self, delta: [f64; 3]) {
        for (axis, d) in self.pos.iter_mut().zip(delta) {
            *axis += d;
        }
    }

    fn add_rotation(&mut self, y_rot: f32, x_rot: f32) {
        self.y_rot += y_rot;
        self.x_rot += x_rot;
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Step {
    at: PosRot,
    tick_offset: i32,
}

#[derive(Clone, Debug, Default)]
struct StepQueue {
    steps: [Step; STEP_CAPACITY],
    head: usize,
    len: usize,
}

impl StepQueue {
    fn is_empty(&self) -> bool {
        self.len == 0
    }

    fn front(&self) -> Option<Step> {
        (self.len > 0).then(|| self.steps[self.head])
    }

    fn pop_front(&mut self) {
        if self.len > 0 {
            self.head = (self.head + 1) % STEP_CAPACITY;
            self.len -= 1;
        }
    }

    fn push(&mut self, step: Step) {
        if self.len == STEP_CAPACITY {
            let last = &mut self.steps[(self.head + self.len - 1) % STEP_CAPACITY];
            last.at = step.at;
            last.tick_offset = last.tick_offset.wrapping_add(step.tick_offset);
        } else {
            self.steps[(self.head + self.len) % STEP_CAPACITY] = step;
            self.len += 1;
        }
    }

    fn clear(&mut self) {
        self.head = 0;
        self.len = 0;
    }

    fn for_each(&mut self, mut f: impl FnMut(&mut Step)) {
        for i in 0..self.len {
            f(&mut self.steps[(self.head + i) % STEP_CAPACITY]);
        }
    }
}

#[derive(Clone, Debug)]
struct Stepped {
    queue: StepQueue,
    last_step: PosRot,
    current_step_ticks: f32,
    remaining_ticks: f32,
    speed: f32,
}

impl Stepped {
    fn new() -> Stepped {
        Stepped {
            queue: StepQueue::default(),
            last_step: PosRot::default(),
            current_step_ticks: 0.0,
            remaining_ticks: 0.0,
            speed: 1.0,
        }
    }

    fn add_step(&mut self, pos: [f64; 3], y_rot: f32, x_rot: f32, tick_offset: i32) {
        self.queue.push(Step {
            at: PosRot { pos, y_rot, x_rot },
            tick_offset,
        });
        self.remaining_ticks += tick_offset as f32;
    }

    fn advance(&mut self, mut ticks: f32, interpolation_steps: i32) {
        let target_speed = (self.remaining_ticks / interpolation_steps as f32).max(1.0);
        self.speed = lerp(1.0 / interpolation_steps as f32, self.speed, target_speed);
        if ticks * self.speed < self.remaining_ticks {
            ticks *= self.speed;
        } else {
            ticks = self.remaining_ticks;
            self.speed = 1.0;
        }
        self.current_step_ticks += ticks;
        self.remaining_ticks -= ticks;
    }

    fn reset(&mut self) {
        self.queue.clear();
        self.remaining_ticks = 0.0;
        self.speed = 1.0;
    }

    fn new_position_and_rotation(&mut self, target: PosRot) -> PosRot {
        while let Some(step) = self.queue.front() {
            let offset = step.tick_offset;
            if self.current_step_ticks < offset as f32 {
                let a = self.current_step_ticks / offset as f32;
                let last = self.last_step;
                return PosRot {
                    pos: std::array::from_fn(|i| lerp_f64(a, last.pos[i], step.at.pos[i])),
                    y_rot: rot_lerp(a, last.y_rot, step.at.y_rot),
                    x_rot: lerp(a, last.x_rot, step.at.x_rot),
                };
            }
            self.current_step_ticks -= offset as f32;
            self.last_step = step.at;
            self.queue.pop_front();
        }
        target
    }
}

#[derive(Clone, Debug)]
enum Kind {
    Linear { remaining_steps: i32 },
    Stepped(Stepped),
}

#[derive(Clone, Debug)]
pub struct Interpolation {
    steps: i32,
    data: PosRot,
    last: PosRot,
    kind: Kind,
}

impl Interpolation {
    pub fn linear(steps: i32) -> Interpolation {
        debug_assert!(
            steps > 0,
            "a zero-length handler is a snap; give the entity none"
        );
        Interpolation {
            steps,
            data: PosRot::default(),
            last: PosRot::default(),
            kind: Kind::Linear { remaining_steps: 0 },
        }
    }

    pub fn stepped(update_interval: i32) -> Interpolation {
        debug_assert!(
            update_interval > 0,
            "every living type has an update interval"
        );
        Interpolation {
            steps: update_interval,
            data: PosRot::default(),
            last: PosRot::default(),
            kind: Kind::Stepped(Stepped::new()),
        }
    }

    pub fn has_active_interpolation(&self) -> bool {
        match &self.kind {
            Kind::Linear { remaining_steps } => *remaining_steps > 0,
            Kind::Stepped(s) => !s.queue.is_empty(),
        }
    }

    pub fn target(&self) -> Option<([f64; 3], f32, f32)> {
        self.has_active_interpolation()
            .then_some((self.data.pos, self.data.y_rot, self.data.x_rot))
    }

    pub fn client_position(&self, entity: [f64; 3]) -> [f64; 3] {
        self.target().map_or(entity, |(pos, _, _)| pos)
    }

    pub fn cancel(&mut self) {
        match &mut self.kind {
            Kind::Linear { remaining_steps } => *remaining_steps = 0,
            Kind::Stepped(s) => s.reset(),
        }
    }

    pub fn interpolate_to(
        &mut self,
        entity: Target<'_>,
        position: Option<&PositionPath>,
        rotation: Option<(f32, f32)>,
    ) {
        let current = if self.has_active_interpolation() {
            self.data
        } else {
            entity.stored()
        };
        let here;
        let path = match position {
            Some(path) => path,
            None => {
                here =
                    PositionPath::Linear(Vec3::new(current.pos[0], current.pos[1], current.pos[2]));
                &here
            }
        };
        let (y_rot, x_rot) = rotation.unwrap_or((current.y_rot, current.x_rot));
        let end = path.end_position();
        let end = [end.x, end.y, end.z];
        let start_immediately = matches!(
            path,
            PositionPath::Stepped {
                start_immediately: true,
                ..
            }
        ) && matches!(self.kind, Kind::Stepped(_));
        if start_immediately
            || !self.has_active_interpolation()
            || !self.data.is(end, y_rot, x_rot)
        {
            self.start_interpolating(&entity, path, end, y_rot, x_rot);
            self.last = entity.stored();
        }
    }

    fn start_interpolating(
        &mut self,
        entity: &Target<'_>,
        path: &PositionPath,
        end: [f64; 3],
        y_rot: f32,
        x_rot: f32,
    ) {
        let steps = self.steps;
        let previous = self.data;
        match &mut self.kind {
            Kind::Linear { remaining_steps } => *remaining_steps = steps,
            Kind::Stepped(s) => {
                if matches!(
                    path,
                    PositionPath::Stepped {
                        start_immediately: true,
                        ..
                    }
                ) {
                    s.reset();
                }
                if s.queue.is_empty() {
                    s.last_step = entity.stored();
                    s.current_step_ticks = 1.0;
                }
                if same_position(end, previous.pos) {
                    s.add_step(end, y_rot, x_rot, steps);
                } else {
                    add_steps(s, path, previous, y_rot, x_rot, steps);
                }
            }
        }
        self.data = PosRot {
            pos: end,
            y_rot,
            x_rot,
        };
    }

    pub fn interpolate(&mut self, entity: Target<'_>) {
        self.interpolate_with(
            entity,
            crate::client::tracking::relative_tick_speed(),
            |_| true,
        );
    }

    pub fn interpolate_with(
        &mut self,
        mut entity: Target<'_>,
        tick_speed: f32,
        fits: impl FnOnce([f64; 3]) -> bool,
    ) {
        if !self.has_active_interpolation() {
            self.cancel();
            return;
        }
        let delta: [f64; 3] = std::array::from_fn(|i| entity.pos[i] - self.last.pos[i]);
        if delta.iter().map(|d| d * d).sum::<f64>() > MIN_DELTA_SQR {
            let shifted: [f64; 3] = std::array::from_fn(|i| self.data.pos[i] + delta[i]);
            if fits(shifted) {
                self.add_delta(delta);
            }
        }
        let y_delta = *entity.y_rot - self.last.y_rot;
        let x_delta = *entity.x_rot - self.last.x_rot;
        self.add_rotation(y_delta, x_delta);

        self.do_interpolate(&mut entity, tick_speed);
        self.last = entity.stored();
    }

    fn add_delta(&mut self, delta: [f64; 3]) {
        self.data.add_delta(delta);
        if let Kind::Stepped(s) = &mut self.kind {
            s.queue.for_each(|step| step.at.add_delta(delta));
            s.last_step.add_delta(delta);
        }
    }

    fn add_rotation(&mut self, y_rot: f32, x_rot: f32) {
        self.data.add_rotation(y_rot, x_rot);
        if let Kind::Stepped(s) = &mut self.kind {
            s.queue.for_each(|step| step.at.add_rotation(y_rot, x_rot));
            s.last_step.add_rotation(y_rot, x_rot);
        }
    }

    fn do_interpolate(&mut self, entity: &mut Target<'_>, tick_speed: f32) {
        let data = self.data;
        let steps = self.steps;
        match &mut self.kind {
            Kind::Linear { remaining_steps } => {
                let alpha = 1.0 / *remaining_steps as f64;
                let pos = std::array::from_fn(|i| lerp_d(alpha, entity.pos[i], data.pos[i]));
                let y_rot = rot_lerp_f64(alpha, *entity.y_rot as f64, data.y_rot as f64) as f32;
                let x_rot = lerp_d(alpha, *entity.x_rot as f64, data.x_rot as f64) as f32;
                *entity.pos = pos;
                entity.set_rot(y_rot, x_rot);
                *remaining_steps -= 1;
            }
            Kind::Stepped(s) => {
                let at = s.new_position_and_rotation(data);
                *entity.pos = at.pos;
                entity.set_rot(at.y_rot, at.x_rot);
                s.advance(tick_speed, steps);
            }
        }
    }
}

fn add_steps(
    s: &mut Stepped,
    path: &PositionPath,
    previous: PosRot,
    y_rot: f32,
    x_rot: f32,
    interpolation_steps: i32,
) {
    match path {
        PositionPath::Linear(pos) => {
            s.add_step([pos.x, pos.y, pos.z], y_rot, x_rot, interpolation_steps)
        }
        PositionPath::Stepped { steps, .. } => {
            if y_rot == previous.y_rot && x_rot == previous.x_rot {
                for step in steps {
                    s.add_step(
                        [step.pos.x, step.pos.y, step.pos.z],
                        y_rot,
                        x_rot,
                        step.tick_offset,
                    );
                }
                return;
            }
            let total = steps
                .iter()
                .fold(0i32, |sum, step| sum.wrapping_add(step.tick_offset));
            let mut offset = 0i32;
            for step in steps {
                offset = offset.wrapping_add(step.tick_offset);
                let a = offset as f32 / total as f32;
                s.add_step(
                    [step.pos.x, step.pos.y, step.pos.z],
                    rot_lerp(a, previous.y_rot, y_rot),
                    lerp(a, previous.x_rot, x_rot),
                    step.tick_offset,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use azalea_protocol::packets::game::c_entity_position_sync::PositionStep;

    struct Entity {
        pos: [f64; 3],
        y_rot: f32,
        x_rot: f32,
    }

    impl Entity {
        fn new() -> Entity {
            Entity {
                pos: [0.0; 3],
                y_rot: 0.0,
                x_rot: 0.0,
            }
        }

        fn target(&mut self) -> Target<'_> {
            Target {
                pos: &mut self.pos,
                y_rot: &mut self.y_rot,
                x_rot: &mut self.x_rot,
            }
        }
    }

    fn to(x: f64) -> PositionPath {
        PositionPath::Linear(Vec3::new(x, 0.0, 0.0))
    }

    fn tick(interp: &mut Interpolation, entity: &mut Entity) {
        interp.interpolate_with(entity.target(), 1.0, |_| true);
    }

    #[test]
    fn a_linear_run_lands_on_the_target() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::linear(DEFAULT_INTERPOLATION_STEPS);
        interp.interpolate_to(entity.target(), Some(&to(3.0)), Some((0.0, 0.0)));
        for expected in [1.0, 2.0, 3.0] {
            tick(&mut interp, &mut entity);
            assert!((entity.pos[0] - expected).abs() < 1e-9, "{}", entity.pos[0]);
        }
        assert!(!interp.has_active_interpolation());
    }

    #[test]
    fn a_stepped_target_is_walked_over_the_interval() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::stepped(3);
        interp.interpolate_to(entity.target(), Some(&to(3.0)), Some((0.0, 0.0)));
        for expected in [1.0, 2.0, 3.0] {
            tick(&mut interp, &mut entity);
            assert!((entity.pos[0] - expected).abs() < 1e-6, "{}", entity.pos[0]);
        }
        assert!(!interp.has_active_interpolation());
    }

    #[test]
    fn a_stepped_path_visits_each_point() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::stepped(2);
        let path = PositionPath::Stepped {
            steps: vec![
                PositionStep {
                    pos: Vec3::new(1.0, 0.0, 0.0),
                    tick_offset: 1,
                },
                PositionStep {
                    pos: Vec3::new(1.0, 2.0, 0.0),
                    tick_offset: 1,
                },
            ],
            start_immediately: false,
        };
        interp.interpolate_to(entity.target(), Some(&path), Some((0.0, 0.0)));
        tick(&mut interp, &mut entity);
        assert_eq!(entity.pos, [1.0, 0.0, 0.0]);
        tick(&mut interp, &mut entity);
        assert_eq!(entity.pos, [1.0, 2.0, 0.0]);
    }

    fn stepped_path(end_x: f64, start_immediately: bool) -> PositionPath {
        PositionPath::Stepped {
            steps: vec![PositionStep {
                pos: Vec3::new(end_x, 0.0, 0.0),
                tick_offset: 1,
            }],
            start_immediately,
        }
    }

    #[test]
    fn a_start_immediately_path_discards_the_running_steps() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::stepped(2);
        let running = PositionPath::Stepped {
            steps: vec![
                PositionStep {
                    pos: Vec3::new(2.0, 0.0, 0.0),
                    tick_offset: 2,
                },
                PositionStep {
                    pos: Vec3::new(4.0, 0.0, 0.0),
                    tick_offset: 2,
                },
            ],
            start_immediately: false,
        };
        interp.interpolate_to(entity.target(), Some(&running), Some((0.0, 0.0)));
        tick(&mut interp, &mut entity);
        assert_eq!(entity.pos, [1.0, 0.0, 0.0]);
        let immediate = stepped_path(3.0, true);
        interp.interpolate_to(entity.target(), Some(&immediate), Some((0.0, 0.0)));
        tick(&mut interp, &mut entity);
        assert_eq!(entity.pos, [3.0, 0.0, 0.0]);
    }

    #[test]
    fn a_stepped_path_without_start_immediately_waits_its_turn() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::stepped(2);
        let running = PositionPath::Stepped {
            steps: vec![
                PositionStep {
                    pos: Vec3::new(2.0, 0.0, 0.0),
                    tick_offset: 2,
                },
                PositionStep {
                    pos: Vec3::new(4.0, 0.0, 0.0),
                    tick_offset: 2,
                },
            ],
            start_immediately: false,
        };
        interp.interpolate_to(entity.target(), Some(&running), Some((0.0, 0.0)));
        tick(&mut interp, &mut entity);
        assert_eq!(entity.pos, [1.0, 0.0, 0.0]);
        let queued = stepped_path(3.0, false);
        interp.interpolate_to(entity.target(), Some(&queued), Some((0.0, 0.0)));
        tick(&mut interp, &mut entity);
        assert_eq!(entity.pos, [2.5, 0.0, 0.0]);
        assert_eq!(interp.target(), Some(([3.0, 0.0, 0.0], 0.0, 0.0)));
    }

    #[test]
    fn re_aiming_at_the_same_target_is_a_no_op() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::linear(3);
        interp.interpolate_to(entity.target(), Some(&to(3.0)), Some((0.0, 0.0)));
        tick(&mut interp, &mut entity);
        interp.interpolate_to(entity.target(), Some(&to(3.0)), Some((0.0, 0.0)));
        tick(&mut interp, &mut entity);
        tick(&mut interp, &mut entity);
        assert!((entity.pos[0] - 3.0).abs() < 1e-9, "{}", entity.pos[0]);
    }

    #[test]
    fn a_rotation_alone_keeps_the_target_position() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::linear(3);
        interp.interpolate_to(entity.target(), Some(&to(3.0)), Some((0.0, 0.0)));
        interp.interpolate_to(entity.target(), None, Some((90.0, 0.0)));
        assert_eq!(interp.target(), Some(([3.0, 0.0, 0.0], 90.0, 0.0)));
    }

    #[test]
    fn the_yaw_wraps_and_the_pitch_does_not() {
        let mut entity = Entity::new();
        entity.y_rot = 350.0;
        entity.x_rot = 30.0;
        let mut interp = Interpolation::linear(3);
        interp.interpolate_to(entity.target(), Some(&to(0.0)), Some((10.0, 0.0)));
        tick(&mut interp, &mut entity);
        assert!((entity.y_rot - 356.666_66).abs() < 1e-3, "{}", entity.y_rot);
        assert!((entity.x_rot - 20.0).abs() < 1e-3, "{}", entity.x_rot);
    }

    #[test]
    fn an_outside_move_shifts_the_target_only_where_it_fits() {
        let mut entity = Entity::new();
        let mut interp = Interpolation::stepped(3);
        interp.interpolate_to(entity.target(), Some(&to(3.0)), Some((0.0, 0.0)));
        entity.pos[1] = 1.0;
        interp.interpolate_with(entity.target(), 1.0, |_| true);
        assert_eq!(interp.target().map(|t| t.0[1]), Some(1.0));
        entity.pos[1] = 2.0;
        interp.interpolate_with(entity.target(), 1.0, |_| false);
        assert_eq!(interp.target().map(|t| t.0[1]), Some(1.0));
    }

    #[test]
    fn a_full_queue_merges_its_tail() {
        let mut s = Stepped::new();
        for i in 0..STEP_CAPACITY + 2 {
            s.add_step([i as f64, 0.0, 0.0], 0.0, 0.0, 1);
        }
        assert_eq!(s.queue.len, STEP_CAPACITY);
        assert_eq!(s.remaining_ticks, (STEP_CAPACITY + 2) as f32);
        let mut last = Step::default();
        s.queue.for_each(|step| last = *step);
        assert_eq!(last.at.pos[0], (STEP_CAPACITY + 1) as f64);
        assert_eq!(last.tick_offset, 3);
    }
}
