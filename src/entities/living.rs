use crate::util::interp::{Interpolation, Target};
use crate::util::mth::{DEG_TO_RAD, lerp, lerp_f64, rot_lerp, wrap_degrees};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwingKind {
    None,
    #[default]
    Whack,
    Stab,
    Clip(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwingAnimation {
    pub kind: SwingKind,
    pub duration: i32,
}

impl SwingAnimation {
    pub const DEFAULT: SwingAnimation = SwingAnimation {
        kind: SwingKind::Whack,
        duration: 6,
    };
}

impl Default for SwingAnimation {
    fn default() -> Self {
        SwingAnimation::DEFAULT
    }
}

impl From<&azalea_inventory::components::SwingAnimation> for SwingAnimation {
    fn from(a: &azalea_inventory::components::SwingAnimation) -> Self {
        use azalea_inventory::components::SwingAnimationKind as K;
        SwingAnimation {
            kind: match a.kind {
                K::None => SwingKind::None,
                K::Whack => SwingKind::Whack,
                K::Stab => SwingKind::Stab,
            },
            duration: a.duration,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SwingDescription {
    pub left_arm: bool,
    pub animation: SwingAnimation,
    pub duration_ticks: i32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cloak {
    pos: [f64; 3],
    old: [f64; 3],
}

impl Cloak {
    pub fn tick(&mut self, wearer: [f64; 3]) {
        const TELEPORT: f64 = 10.0;

        self.old = self.pos;
        for axis in 0..3 {
            let delta = wearer[axis] - self.pos[axis];
            if delta.abs() > TELEPORT {
                self.pos[axis] = wearer[axis];
                self.old[axis] = wearer[axis];
            } else {
                self.pos[axis] += delta * 0.25;
            }
        }
    }

    pub fn cape(&self, core: &LivingCore, body_rot: f32, fly_scale: f32, t: f32) -> [f32; 3] {
        let [dx, dy, dz]: [f64; 3] = std::array::from_fn(|i| {
            lerp_f64(t, self.old[i], self.pos[i]) - lerp_f64(t, core.pos_old[i], core.pos[i])
        });
        let body_yaw = body_rot * DEG_TO_RAD;
        let (forward_x, forward_z) = (body_yaw.sin() as f64, -body_yaw.cos() as f64);
        [
            ((dy * 10.0) as f32).clamp(-6.0, 32.0),
            ((dx * forward_x + dz * forward_z) as f32 * 100.0 * (1.0 - fly_scale))
                .clamp(0.0, 150.0),
            ((dx * forward_z - dz * forward_x) as f32 * 100.0).clamp(-20.0, 20.0),
        ]
    }
}

pub fn flying_y_rot(yaw: f32, pitch: f32, movement: [f64; 3]) -> Option<f32> {
    const MIN_HORIZONTAL_SQR: f64 = 9.999_999_747_378_752e-6;

    let look = azalea::entity::view_vector(azalea::entity::LookDirection::new(yaw, pitch));
    let move_sqr = movement[0] * movement[0] + movement[2] * movement[2];
    let look_sqr = look.x * look.x + look.z * look.z;
    if move_sqr <= MIN_HORIZONTAL_SQR || look_sqr <= MIN_HORIZONTAL_SQR {
        return None;
    }
    let (move_len, look_len) = (move_sqr.sqrt(), look_sqr.sqrt());
    let dot = (movement[0] / move_len) * (look.x / look_len)
        + (movement[2] / move_len) * (look.z / look_len);
    let sign = movement[0] * look.z - movement[2] * look.x;
    let sign = if sign == 0.0 { 0.0 } else { sign.signum() };
    Some((sign * dot.abs().min(1.0).acos()) as f32)
}

pub const HURT_DURATION: u32 = 10;

pub const MAX_HEAD_ROTATION: f32 = 50.0;

const LERP_HEAD_STEPS: i32 = 3;

const BODY_ROT_MOVEMENT_THRESHOLD: f32 = 0.002_500_000_2;

const MOB_MOVEMENT_THRESHOLD: f64 = 2.500_000_277_905_201e-7;
const HEAD_STABLE_ANGLE: f32 = 15.0;
const FACE_FORWARD_DELAY: i32 = 10;
const FACE_FORWARD_TICKS: f32 = 10.0;

fn rotate_if_necessary(base: f32, target: f32, max: f32) -> f32 {
    target - wrap_degrees(target - base).clamp(-max, max)
}

fn unwind(old: &mut f32, new: f32) {
    while new - *old < -180.0 {
        *old -= 360.0;
    }
    while new - *old >= 180.0 {
        *old += 360.0;
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WalkAnim {
    speed_old: f32,
    speed: f32,
    position: f32,
    position_scale: f32,
}

impl WalkAnim {
    pub fn new() -> WalkAnim {
        WalkAnim {
            speed_old: 0.0,
            speed: 0.0,
            position: 0.0,
            position_scale: 1.0,
        }
    }

    pub fn update(&mut self, target_speed: f32, factor: f32, position_scale: f32) {
        self.speed_old = self.speed;
        self.speed += (target_speed - self.speed) * factor;
        self.position += self.speed;
        self.position_scale = position_scale;
    }

    pub fn stop(&mut self) {
        self.speed_old = 0.0;
        self.speed = 0.0;
        self.position = 0.0;
    }

    pub fn set_speed(&mut self, speed: f32) {
        self.speed = speed;
    }

    pub fn current_speed(&self) -> f32 {
        self.speed
    }

    pub fn speed(&self, partial: f32) -> f32 {
        lerp(partial, self.speed_old, self.speed).min(1.0)
    }

    pub fn position(&self, partial: f32) -> f32 {
        (self.position - self.speed * (1.0 - partial)) * self.position_scale
    }
}

impl Default for WalkAnim {
    fn default() -> Self {
        WalkAnim::new()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SwimAmount {
    amount: f32,
    old: f32,
}

impl SwimAmount {
    pub const fn new() -> SwimAmount {
        SwimAmount {
            amount: 0.0,
            old: 0.0,
        }
    }

    pub fn tick(&mut self, swimming: bool) {
        self.old = self.amount;
        self.amount = if swimming {
            (self.amount + 0.09).min(1.0)
        } else {
            (self.amount - 0.09).max(0.0)
        };
    }

    pub fn get(&self, partial: f32) -> f32 {
        lerp(partial, self.old, self.amount)
    }
}

#[derive(Clone, Debug, Default)]
pub struct LivingCore {
    pub pos: [f64; 3],
    pub pos_old: [f64; 3],
    pub body_rot: f32,
    pub body_rot_old: f32,
    head_stable_time: i32,
    last_stable_head: f32,
    pub carries_mob: bool,
    pub head_rot: f32,
    pub head_rot_old: f32,
    pub y_rot: f32,
    pub y_rot_old: f32,
    pub x_rot: f32,
    pub x_rot_old: f32,
    pub interp: Option<Interpolation>,
    lerp_head_steps: i32,
    lerp_y_head_rot: f32,
    raw_pos: [f64; 3],
    raw_y_rot: f32,
    raw_x_rot: f32,
    raw_head_rot: f32,
    pub walk: WalkAnim,
    swing: Option<SwingDescription>,
    swing_ticks: i32,
    swing_anim: f32,
    swing_anim_old: f32,
    swing_effect: i32,
    swing_26_2: bool,
    death_time: u32,
    hurt_time: u32,
}

impl LivingCore {
    pub fn start(
        &mut self,
        pos: [f64; 3],
        y_rot: f32,
        x_rot: f32,
        head_rot: f32,
        interp: Option<Interpolation>,
    ) {
        self.interp = interp;
        self.pos = pos;
        self.pos_old = pos;
        self.y_rot = y_rot;
        self.x_rot = x_rot;
        self.body_rot = head_rot;
        self.head_rot = head_rot;
        self.raw_pos = pos;
        self.raw_y_rot = y_rot;
        self.raw_x_rot = x_rot;
        self.raw_head_rot = head_rot;
    }

    pub fn handle_movement_packets(
        &mut self,
        pos: [f64; 3],
        y_rot: f32,
        x_rot: f32,
    ) -> Option<([f64; 3], f32, f32)> {
        if pos == self.raw_pos && y_rot == self.raw_y_rot && x_rot == self.raw_x_rot {
            return None;
        }
        self.raw_pos = pos;
        self.raw_y_rot = y_rot;
        self.raw_x_rot = x_rot;
        if self.interp.is_some() {
            return None;
        }
        Some((pos, y_rot, x_rot))
    }

    pub fn seat(&mut self, pos: [f64; 3]) {
        self.pos = pos;
        self.raw_pos = pos;
    }

    pub fn rotate_head(&mut self, head_rot: f32, lerp: bool) {
        if head_rot == self.raw_head_rot {
            return;
        }
        self.raw_head_rot = head_rot;
        if lerp {
            self.lerp_y_head_rot = head_rot;
            self.lerp_head_steps = LERP_HEAD_STEPS;
        } else {
            self.head_rot = head_rot;
        }
    }

    pub fn latch(&mut self) {
        self.pos_old = self.pos;
        self.y_rot_old = self.y_rot;
        self.x_rot_old = self.x_rot;
        self.body_rot_old = self.body_rot;
        self.head_rot_old = self.head_rot;
    }

    pub fn step_interpolation(&mut self) {
        if let Some(interp) = self.interp.as_mut()
            && interp.has_active_interpolation()
        {
            interp.interpolate(Target {
                pos: &mut self.pos,
                y_rot: &mut self.y_rot,
                x_rot: &mut self.x_rot,
            });
        }
        if self.lerp_head_steps > 0 {
            self.head_rot = rot_lerp(
                1.0 / self.lerp_head_steps as f32,
                self.head_rot,
                self.lerp_y_head_rot,
            );
            self.lerp_head_steps -= 1;
        }
    }

    pub fn tick_counters(&mut self, dead: bool) {
        self.death_time = if dead {
            (self.death_time + 1).min(20)
        } else {
            0
        };
        if self.hurt_time > 0 {
            self.hurt_time -= 1;
        }
        self.tick_swing();
    }

    fn tick_swing(&mut self) {
        self.swing_anim_old = self.swing_anim;
        let Some(swing) = self.swing else {
            self.swing_anim = 0.0;
            return;
        };
        if self.swing_26_2 {
            self.tick_swing_26_2(swing.duration_ticks);
            return;
        }
        if swing.duration_ticks > 0 {
            self.swing_anim = (self.swing_ticks as f32 / swing.duration_ticks as f32).min(1.0);
        }
        let ticks = self.swing_ticks;
        self.swing_ticks += 1;
        if ticks > swing.duration_ticks {
            self.swing = None;
            self.swing_anim = 0.0;
        }
    }

    fn tick_swing_26_2(&mut self, duration: i32) {
        if self.swing_ticks >= duration {
            self.swing = None;
            self.swing_anim = 0.0;
            return;
        }
        self.swing_anim = self.swing_ticks as f32 / duration as f32;
        self.swing_ticks += 1;
    }

    pub fn follow_held_swing(&mut self, held: [SwingAnimation; 2], main_arm_left: bool) {
        if self.swing_26_2
            && let Some(swing) = self.swing.as_mut()
            && !matches!(swing.animation.kind, SwingKind::Clip(_))
        {
            swing.animation = held[usize::from(swing.left_arm != main_arm_left)];
            swing.duration_ticks = swing.animation.duration + self.swing_effect;
        }
    }

    pub fn set_swing_effect(&mut self, ticks: i32) {
        self.swing_effect = ticks;
    }

    pub fn turn_body(&mut self) {
        let xd = self.pos[0] - self.pos_old[0];
        let zd = self.pos[2] - self.pos_old[2];
        let mut target = self.body_rot;
        if ((xd * xd + zd * zd) as f32) > BODY_ROT_MOVEMENT_THRESHOLD {
            let walk = (zd.atan2(xd) as f32).to_degrees() - 90.0;
            let diff = (wrap_degrees(self.y_rot) - walk).abs();
            target = if (95.0..265.0).contains(&diff) {
                walk - 180.0
            } else {
                walk
            };
        }
        if self.swing_anim > 0.0 {
            target = self.y_rot;
        }

        self.body_rot += wrap_degrees(target - self.body_rot) * 0.3;
        let head_diff = wrap_degrees(self.y_rot - self.body_rot);
        if head_diff.abs() > MAX_HEAD_ROTATION {
            self.body_rot += head_diff - head_diff.signum() * MAX_HEAD_ROTATION;
        }
        self.range_checks();
    }

    pub fn turn_mob(&mut self, max_head: f32) {
        let xd = self.pos[0] - self.pos_old[0];
        let zd = self.pos[2] - self.pos_old[2];
        if xd * xd + zd * zd > MOB_MOVEMENT_THRESHOLD {
            self.body_rot = self.y_rot;
            self.head_rot = rotate_if_necessary(self.head_rot, self.body_rot, max_head);
            self.last_stable_head = self.head_rot;
            self.head_stable_time = 0;
        } else if !self.carries_mob {
            if (self.head_rot - self.last_stable_head).abs() > HEAD_STABLE_ANGLE {
                self.head_stable_time = 0;
                self.last_stable_head = self.head_rot;
                self.body_rot = rotate_if_necessary(self.body_rot, self.head_rot, max_head);
            } else {
                self.head_stable_time += 1;
                let turning = self.head_stable_time - FACE_FORWARD_DELAY;
                if turning > 0 {
                    let left = 1.0 - (turning as f32 / FACE_FORWARD_TICKS).min(1.0);
                    self.body_rot =
                        rotate_if_necessary(self.body_rot, self.head_rot, max_head * left);
                }
            }
        }
    }

    pub fn clamp_head_to_body(&mut self, max_head: f32) {
        let delta = wrap_degrees(self.body_rot - self.head_rot);
        self.head_rot += delta - delta.clamp(-max_head, max_head);
    }

    pub fn range_checks(&mut self) {
        unwind(&mut self.y_rot_old, self.y_rot);
        unwind(&mut self.body_rot_old, self.body_rot);
        unwind(&mut self.x_rot_old, self.x_rot);
        unwind(&mut self.head_rot_old, self.head_rot);
    }

    pub fn swing(&mut self, left_arm: bool, animation: SwingAnimation) -> bool {
        self.swing_by(left_arm, animation, crate::util::wire_before_26_3())
    }

    fn swing_by(&mut self, left_arm: bool, animation: SwingAnimation, rules_26_2: bool) -> bool {
        if let Some(current) = self.swing
            && self.swing_ticks <= current.duration_ticks / 2
            && self.swing_ticks > 0
        {
            return false;
        }
        let next = SwingDescription {
            left_arm,
            animation,
            duration_ticks: animation.duration + self.swing_effect,
        };
        self.swing_26_2 = rules_26_2;
        if self.swing != Some(next) && !rules_26_2 {
            self.swing_anim_old = 0.0;
            self.swing_anim = 0.0;
        }
        self.swing = Some(next);
        self.swing_ticks = 0;
        true
    }

    pub fn hurt(&mut self) {
        self.hurt_time = HURT_DURATION;
    }

    pub fn clear_hurt(&mut self) {
        self.hurt_time = 0;
        self.death_time = 0;
    }

    pub fn hurt_time(&self, partial: f32) -> f32 {
        self.hurt_time as f32 - partial
    }

    pub fn damage(&mut self) {
        self.walk.set_speed(1.5);
        self.hurt();
    }

    pub fn current_swing(&self) -> Option<SwingDescription> {
        self.swing
    }

    pub fn swing_animation(&self, partial: f32) -> f32 {
        let target = if self.swing_anim >= self.swing_anim_old {
            self.swing_anim
        } else {
            self.swing_anim + 1.0
        };
        lerp(partial, self.swing_anim_old, target)
    }

    pub fn death_time(&self, partial: f32) -> f32 {
        if self.death_time > 0 {
            self.death_time as f32 + partial
        } else {
            0.0
        }
    }

    pub fn has_red_overlay(&self) -> bool {
        self.hurt_time > 0 || self.death_time > 0
    }

    pub fn body_rot_pair(&self) -> (f32, f32) {
        (self.body_rot_old, self.body_rot)
    }

    pub fn position(&self, partial: f32) -> [f64; 3] {
        std::array::from_fn(|i| lerp_f64(partial, self.pos_old[i], self.pos[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cloak_chases_and_teleports() {
        let mut cloak = Cloak::default();
        cloak.tick([4.0, 0.0, 0.0]);
        assert_eq!((cloak.old[0], cloak.pos[0]), (0.0, 1.0));
        cloak.tick([4.0, 0.0, 20.0]);
        assert_eq!((cloak.old[0], cloak.pos[0]), (1.0, 1.75));
        assert_eq!((cloak.old[2], cloak.pos[2]), (20.0, 20.0));
    }

    #[test]
    fn the_glide_rolls_toward_the_travel() {
        assert_eq!(flying_y_rot(0.0, 0.0, [0.0, -1.0, 0.0]), None);
        assert!(flying_y_rot(0.0, 0.0, [0.0, 0.0, 1.0]).unwrap().abs() < 1e-3);
        let left = flying_y_rot(0.0, 0.0, [1.0, 0.0, 1.0]).unwrap();
        let right = flying_y_rot(0.0, 0.0, [-1.0, 0.0, 1.0]).unwrap();
        assert!((left - std::f32::consts::FRAC_PI_4).abs() < 1e-3, "{left}");
        assert!((left + right).abs() < 1e-3);
    }

    fn arc(core: &mut LivingCore, ticks: usize) -> Vec<f32> {
        (0..ticks)
            .map(|_| {
                core.tick_swing();
                core.swing_anim
            })
            .collect()
    }

    #[test]
    fn a_one_tick_swing_shows_on_26_3_and_not_on_26_2() {
        let still = SwingAnimation {
            kind: SwingKind::None,
            duration: 1,
        };
        let mut core = LivingCore::default();
        assert!(core.swing_by(false, still, false));
        assert_eq!(arc(&mut core, 3), [0.0, 1.0, 0.0]);
        assert!(core.swing_by(false, still, true));
        assert_eq!(arc(&mut core, 3), [0.0; 3]);
        assert!(core.current_swing().is_none());
    }

    #[test]
    fn a_26_2_swing_ends_on_its_duration() {
        let mut core = LivingCore::default();
        assert!(core.swing_by(
            false,
            SwingAnimation {
                kind: SwingKind::Whack,
                duration: 4
            },
            true
        ));
        assert_eq!(arc(&mut core, 5), [0.0, 0.25, 0.5, 0.75, 0.0]);
    }

    #[test]
    fn a_26_2_swing_follows_the_held_stack() {
        let long = SwingAnimation {
            kind: SwingKind::Stab,
            duration: 1_000_000_000,
        };
        let still = SwingAnimation {
            kind: SwingKind::None,
            duration: 1,
        };
        let mut core = LivingCore::default();
        assert!(core.swing_by(false, long, true));
        arc(&mut core, 10);
        assert!(!core.swing_by(false, long, true));
        core.follow_held_swing([still, SwingAnimation::DEFAULT], false);
        arc(&mut core, 1);
        assert!(core.current_swing().is_none());
        assert!(core.swing_by(false, still, true));
    }
}
