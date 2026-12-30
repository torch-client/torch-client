use azalea_registry::builtin::EntityKind;

use super::display::DisplayAnim;
use super::living::{Cloak, LivingCore, MAX_HEAD_ROTATION, SwimAmount, SwingAnimation};
use super::physics::{Body, Level, Motion, RestMemo, Shape};
use super::state::{
    AnimationState, Avatar, Direction, EntityState, Extras, ExtrasShared, NewCartPose, Pose,
    RailPose, TargetBody, anim_slot,
};
use crate::util::interp::{DEFAULT_INTERPOLATION_STEPS, Interpolation};
use crate::util::javarandom::JavaRandom;
use crate::util::minecart_lerp::{CartRide, LerpView};
use crate::util::mth::ease::in_out_sine as ease_in_out_sine;
pub use crate::util::mth::{lerp, rot_lerp, rot_lerp_capped, wrap_degrees};
use crate::util::rail::{self, RailShape};

const BINARY_ANIMATOR_LENGTH: i32 = 10;

fn binary_animator_tick(ticks: i32, active: bool) -> i32 {
    if active {
        (ticks + 1).min(BINARY_ANIMATOR_LENGTH)
    } else {
        (ticks - 1).max(0)
    }
}

fn binary_animator_factor(old: i32, ticks: i32, partial: f32) -> f32 {
    ease_in_out_sine(lerp(partial, old as f32, ticks as f32) / BINARY_ANIMATOR_LENGTH as f32)
}

#[derive(Clone, Debug)]
pub struct TickInput {
    pub simulate: bool,
    pub pos: [f64; 3],
    pub y_rot: f32,
    pub head_rot: Option<f32>,
    pub x_rot: f32,
    pub is_living: bool,
    pub velocity: Option<([f64; 3], u64)>,
    pub pose: Pose,
    pub dead: bool,
    pub is_in_water: bool,
    pub is_in_lava: bool,
    pub is_shaking: bool,
    pub is_auto_spin_attack: bool,
    pub is_invisible: bool,
    pub display_fire: bool,
    pub scale: f32,
    pub bounding_box_width: f32,
    pub bounding_box_height: f32,
    pub eye_height: f32,
    pub bed_orientation: Option<Direction>,
    pub walk_factor: f32,
    pub walk_halted: bool,
    pub is_passenger: bool,
    pub swell_dir: i32,
    pub ignited: bool,
    pub max_fuse: i32,
    pub peek_target: f32,
    pub paddling_left: bool,
    pub paddling_right: bool,
    pub lying: bool,
    pub relax_state_one: bool,
    pub on_ground: bool,
    pub playing_dead: bool,
    pub open_mouth: bool,
    pub head_targets: [Option<[f64; 3]>; 2],
    pub attached_to: Option<u32>,
    pub attach: Option<Attachment>,
    pub attack_target: Option<TargetBody>,
    pub shared: std::sync::Arc<ExtrasShared>,
    pub eating: bool,
    pub driven: bool,
    pub leash_holder: Option<i32>,
    pub outline: u32,
    pub camel_pose: (bool, i64),
    pub no_ai: bool,
    pub dragon_egg_y: Option<i32>,
    pub crystals: Option<std::sync::Arc<[CrystalBody]>>,
}

#[derive(Clone, Copy, Debug)]
pub struct CrystalBody {
    pub id: i32,
    pub pos: [f64; 3],
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attachment {
    pub pos: [f64; 3],
    pub velocity: [f64; 3],
}

impl TickInput {
    pub fn shared_mut(&mut self) -> &mut ExtrasShared {
        std::sync::Arc::make_mut(&mut self.shared)
    }
}

impl TickInput {
    pub fn new() -> TickInput {
        TickInput {
            simulate: true,
            pos: [0.0; 3],
            y_rot: 0.0,
            head_rot: None,
            x_rot: 0.0,
            is_living: true,
            velocity: None,
            pose: Pose::Standing,
            dead: false,
            is_in_water: false,
            is_in_lava: false,
            is_shaking: false,
            is_auto_spin_attack: false,
            is_invisible: false,
            display_fire: false,
            scale: 1.0,
            bounding_box_width: 0.6,
            bounding_box_height: 1.8,
            eye_height: 1.62,
            bed_orientation: None,
            walk_factor: 0.4,
            walk_halted: false,
            is_passenger: false,
            swell_dir: -1,
            ignited: false,
            max_fuse: -1,
            peek_target: 0.0,
            paddling_left: false,
            paddling_right: false,
            lying: false,
            relax_state_one: false,
            on_ground: false,
            playing_dead: false,
            open_mouth: false,
            head_targets: [None; 2],
            attached_to: None,
            attach: None,
            attack_target: None,
            shared: std::sync::Arc::new(ExtrasShared::default()),
            eating: false,
            driven: false,
            leash_holder: None,
            outline: 0,
            camel_pose: (false, i64::MAX),
            no_ai: false,
            dragon_egg_y: None,
            crystals: None,
        }
    }
}

pub fn walk_target(kind: EntityKind, old_pos: [f64; 3], pos: [f64; 3]) -> f32 {
    let use_y = matches!(kind, EntityKind::Parrot | EntityKind::Bee);
    let dx = (pos[0] - old_pos[0]) as f32;
    let dy = if use_y {
        (pos[1] - old_pos[1]) as f32
    } else {
        0.0
    };
    let dz = (pos[2] - old_pos[2]) as f32;
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    match kind {
        EntityKind::Frog => (distance * 25.0).min(1.0),
        EntityKind::Creaking => (distance * 25.0).min(3.0),
        EntityKind::Camel | EntityKind::CamelHusk => (distance * 6.0).min(1.0),
        _ => (distance * 4.0).min(1.0),
    }
}

pub fn walk_factor(kind: EntityKind) -> f32 {
    match kind {
        EntityKind::Camel | EntityKind::CamelHusk => 0.2,
        _ => 0.4,
    }
}

const MAX_SWELL: i32 = 30;

const EAT_ANIMATION_TICKS: i32 = 40;

const MINECART_TNT_FUSE: i32 = 80;

pub(crate) fn guardian_attack_duration(kind: EntityKind) -> i32 {
    if kind == EntityKind::ElderGuardian {
        60
    } else {
        80
    }
}

pub(crate) fn stand_anim_step(stand: f32, standing: bool) -> f32 {
    if standing {
        (stand + (1.0 - stand) * 0.4 + 0.05).min(1.0)
    } else {
        (stand + (0.8 * stand * stand * stand - stand) * 0.6 - 0.05).max(0.0)
    }
}

const PADDLE_STEP: f32 = std::f32::consts::FRAC_PI_8;

const WIGGLE_TICKS: i32 = 5;

const WARDEN_ANGRY_ANGER: f32 = 80.0;

const CAMEL_DASH_COOLDOWN: i32 = 55;

const ARROW_SHAKE_TICKS: i32 = 7;

const EVOKER_FANGS_LIFE: i32 = 22;

const RABBIT_JUMP_DURATION: i32 = 15;

const ARMADILLO_SCARED_DURATION: i32 = 50;

const ARMADILLO_ROLLING_HIDE_AFTER: i64 = 5;
const ARMADILLO_UNROLLING_HIDE_UNTIL: i64 = 26;

const CREAKING_ATTACK_TICKS: i32 = 15;
const CREAKING_INVULNERABLE_TICKS: i32 = 8;

const GOAT_LOWER_HEAD_TICKS: i32 = 20;

const PHANTOM_FLAP_OFFSET: i32 = 3;

pub fn sheep_wool_color(bits: u8) -> u8 {
    bits & 0x0f
}

pub fn horse_open_mouth(bits: u8) -> bool {
    bits & 0x40 != 0
}

pub fn dragon_phase_is_sitting(phase: i32) -> bool {
    matches!(phase, 5 | 6 | 7 | 10)
}

fn dragon_phase_is_landing_or_taking_off(phase: i32) -> bool {
    matches!(phase, 3 | 4)
}

const DRAGON_HISTORY: usize = 64;

pub const DRAGON_DEATH_TICKS: f32 = 200.0;

#[derive(Clone, Debug)]
struct DragonAnim {
    samples: [super::state::DragonSample; DRAGON_HISTORY],
    head: i32,
    death_time: i32,
    dying: bool,
    nearest_crystal: Option<i32>,
    egg_y: Option<i32>,
}

impl DragonAnim {
    fn new() -> DragonAnim {
        DragonAnim {
            samples: [super::state::DragonSample::default(); DRAGON_HISTORY],
            head: -1,
            death_time: 0,
            dying: false,
            nearest_crystal: None,
            egg_y: None,
        }
    }

    fn record(&mut self, y: f64, y_rot: f32) {
        let sample = super::state::DragonSample { y, y_rot };
        if self.head < 0 {
            self.samples = [sample; DRAGON_HISTORY];
        }
        self.head += 1;
        if self.head == DRAGON_HISTORY as i32 {
            self.head = 0;
        }
        self.samples[self.head as usize] = sample;
    }

    fn get(&self, delay: usize) -> super::state::DragonSample {
        self.samples[((self.head - delay as i32) & (DRAGON_HISTORY as i32 - 1)) as usize]
    }

    fn get_lerp(&self, delay: usize, partial: f32) -> super::state::DragonSample {
        let sample = self.get(delay);
        let old = self.get(delay + 1);
        super::state::DragonSample {
            y: crate::util::mth::lerp_f64(partial, old.y, sample.y),
            y_rot: rot_lerp(partial, old.y_rot, sample.y_rot),
        }
    }

    fn check_crystals(
        &mut self,
        rng: &mut JavaRandom,
        pos: [f64; 3],
        width: f32,
        height: f32,
        crystals: &[CrystalBody],
    ) {
        if let Some(id) = self.nearest_crystal
            && !crystals.iter().any(|c| c.id == id)
        {
            self.nearest_crystal = None;
        }
        if rng.next_int(10) != 0 {
            return;
        }
        const INFLATE: f64 = 32.0;
        let half = f64::from(width) / 2.0;
        let min = [
            pos[0] - half - INFLATE,
            pos[1] - INFLATE,
            pos[2] - half - INFLATE,
        ];
        let max = [
            pos[0] + half + INFLATE,
            pos[1] + f64::from(height) + INFLATE,
            pos[2] + half + INFLATE,
        ];
        let mut nearest = None;
        let mut distance = f64::MAX;
        for c in crystals {
            let half = f64::from(c.width) / 2.0;
            let lo = [c.pos[0] - half, c.pos[1], c.pos[2] - half];
            let hi = [
                c.pos[0] + half,
                c.pos[1] + f64::from(c.height),
                c.pos[2] + half,
            ];
            if !(0..3).all(|a| lo[a] < max[a] && hi[a] > min[a]) {
                continue;
            }
            let dist: f64 = (0..3).map(|a| (c.pos[a] - pos[a]).powi(2)).sum();
            if dist < distance {
                distance = dist;
                nearest = Some(c.id);
            }
        }
        self.nearest_crystal = nearest;
    }
}

const SHULKER_TELEPORT_TICKS: i32 = 6;

fn vehicle_synced(k: &mut KindAnim, old: &ExtrasShared, new: &ExtrasShared) {
    if new.hurt_time != old.hurt_time {
        k.vehicle_hurt = new.hurt_time as i32;
    }
    if new.damage != old.damage {
        k.vehicle_damage = new.damage;
    }
}

fn fuse_synced(k: &mut KindAnim, input: &TickInput) {
    if input.max_fuse != k.cube_max_fuse {
        k.cube_max_fuse = input.max_fuse;
        k.cube_fuse = input.max_fuse;
    }
}

fn dash_synced(k: &mut KindAnim, input: &TickInput, first_tick: bool) {
    if !first_tick && input.shared.dash != k.dash_old && k.dash_cooldown == 0 {
        k.dash_cooldown = CAMEL_DASH_COOLDOWN;
    }
    k.dash_old = input.shared.dash;
}

fn in_ground_synced(k: &mut KindAnim, input: &TickInput, first_tick: bool) {
    if !first_tick && input.shared.in_ground && !k.was_in_ground && k.shake_time <= 0 {
        k.shake_time = ARROW_SHAKE_TICKS;
    }
    k.was_in_ground = input.shared.in_ground;
}

fn max_head_y_rot(kind: EntityKind) -> f32 {
    match kind {
        EntityKind::Axolotl | EntityKind::Dolphin => 1.0,
        EntityKind::Frog => 5.0,
        EntityKind::Goat => 15.0,
        EntityKind::Breeze | EntityKind::Camel | EntityKind::CamelHusk => 30.0,
        EntityKind::Armadillo => 32.0,
        EntityKind::Ravager => 45.0,
        EntityKind::Sniffer => 50.0,
        EntityKind::Shulker => 180.0,
        _ => 75.0,
    }
}

pub(crate) fn interpolation_for(kind: EntityKind, is_living: bool) -> Option<Interpolation> {
    if is_display(kind) {
        return Some(Interpolation::linear(0));
    }
    if matches!(kind, EntityKind::Shulker) {
        return None;
    }
    if is_living {
        return Some(Interpolation::stepped(living_update_interval(kind)));
    }
    let linear = crate::play::riding::Hull::of(kind).is_some()
        || (is_minecart(kind) && !crate::client::tracking::minecart_improvements())
        || matches!(kind, EntityKind::ExperienceOrb | EntityKind::FishingBobber);
    linear.then(|| Interpolation::linear(DEFAULT_INTERPOLATION_STEPS))
}

pub(crate) fn living_update_interval(kind: EntityKind) -> i32 {
    match kind {
        EntityKind::Allay | EntityKind::Mannequin | EntityKind::Player => 2,
        _ => 3,
    }
}

fn block_pos(pos: [f64; 3]) -> [i32; 3] {
    [
        pos[0].floor() as i32,
        pos[1].floor() as i32,
        pos[2].floor() as i32,
    ]
}

impl Default for TickInput {
    fn default() -> Self {
        TickInput::new()
    }
}

pub(crate) fn is_display(kind: EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::BlockDisplay | EntityKind::ItemDisplay | EntityKind::TextDisplay
    )
}

pub(crate) fn is_minecart(kind: EntityKind) -> bool {
    matches!(
        kind,
        EntityKind::Minecart
            | EntityKind::ChestMinecart
            | EntityKind::CommandBlockMinecart
            | EntityKind::FurnaceMinecart
            | EntityKind::HopperMinecart
            | EntityKind::SpawnerMinecart
            | EntityKind::TntMinecart
    )
}

const RAIL_PATCH_CELLS: usize = 512;

#[derive(Clone, Copy, Debug)]
struct RailPatch {
    origin: [i32; 3],
    size: [u8; 3],
    cells: [u8; RAIL_PATCH_CELLS],
}

impl RailPatch {
    fn capture(level: &dyn Level, old: [f64; 3], new: [f64; 3]) -> Option<RailPatch> {
        let cell = |p: [f64; 3]| p.map(|v| v.floor() as i32);
        let to = cell(new);
        let cells = |from: [i32; 3]| {
            let span = |i: usize| (i64::from(from[i]) - i64::from(to[i])).abs();
            (span(0) + 3) * (span(1) + 4) * (span(2) + 3)
        };
        let from = Some(cell(old))
            .filter(|from| cells(*from) <= RAIL_PATCH_CELLS as i64)
            .unwrap_or(to);
        let lo: [i32; 3] = std::array::from_fn(|i| from[i].min(to[i]));
        let hi: [i32; 3] = std::array::from_fn(|i| from[i].max(to[i]));

        let on_rail = (lo[0]..=hi[0]).any(|x| {
            (lo[2]..=hi[2]).any(|z| (lo[1] - 1..=hi[1]).any(|y| level.rail([x, y, z]).is_some()))
        });
        if !on_rail {
            return None;
        }

        let origin = [lo[0] - 1, lo[1] - 2, lo[2] - 1];
        let size = [
            (hi[0] - lo[0] + 3) as u8,
            (hi[1] - lo[1] + 4) as u8,
            (hi[2] - lo[2] + 3) as u8,
        ];
        let mut patch = RailPatch {
            origin,
            size,
            cells: [0; RAIL_PATCH_CELLS],
        };
        for y in 0..i32::from(size[1]) {
            for z in 0..i32::from(size[2]) {
                for x in 0..i32::from(size[0]) {
                    let at = [origin[0] + x, origin[1] + y, origin[2] + z];
                    if let (Some(shape), Some(i)) = (level.rail(at), patch.index(at)) {
                        patch.cells[i] = shape as u8;
                    }
                }
            }
        }
        Some(patch)
    }

    fn index(&self, at: [i32; 3]) -> Option<usize> {
        let mut rel = [0usize; 3];
        for i in 0..3 {
            let d = at[i].checked_sub(self.origin[i])?;
            if d < 0 || d >= i32::from(self.size[i]) {
                return None;
            }
            rel[i] = d as usize;
        }
        let [sx, _, sz] = self.size.map(usize::from);
        Some((rel[1] * sz + rel[2]) * sx + rel[0])
    }

    fn pose(&self, at: [f64; 3]) -> Option<RailPose> {
        let missed = std::cell::Cell::new(false);
        let rail_at = |block: [i32; 3]| match self.index(block) {
            Some(i) => RailShape::from_u8(self.cells[i]),
            None => {
                missed.set(true);
                None
            }
        };
        let [x, y, z] = at;
        let half_length = f64::from(0.3f32);
        let on = rail::pos(&rail_at, x, y, z);
        let front = rail::pos_offs(&rail_at, x, y, z, half_length);
        let back = rail::pos_offs(&rail_at, x, y, z, -half_length);
        if missed.get() {
            return None;
        }
        let on = on?;
        let front = front.unwrap_or(on);
        let back = back.unwrap_or(on);
        let dir = [back[0] - front[0], back[1] - front[1], back[2] - front[2]];
        let length = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
        let turn = (length != 0.0).then(|| {
            let yaw = dir[2].atan2(dir[0]).to_degrees();
            let pitch = (dir[1] / length).atan() * 73.0;
            (yaw as f32, pitch as f32)
        });
        Some(RailPose {
            offset: [
                (on[0] - x) as f32,
                ((front[1] + back[1]) / 2.0 - y) as f32,
                (on[2] - z) as f32,
            ],
            turn,
        })
    }
}

#[derive(Clone, Debug)]
struct KindAnim {
    attach_pos: Option<[i32; 3]>,
    teleport_interp: i32,
    swell: f32,
    swell_old: f32,
    peek: f32,
    peek_old: f32,
    jump: f32,
    jump_old: f32,
    swell_counter: i32,
    paddle: [f32; 2],
    paddle_old: [f32; 2],
    bubble_multiplier: f32,
    bubble_angle: f32,
    bubble_angle_old: f32,
    vehicle_hurt: i32,
    vehicle_damage: f32,
    out_of_control_ticks: f32,
    eat_ticks: i32,
    wet: bool,
    shaking: bool,
    shake_anim: f32,
    shake_anim_old: f32,
    interest: f32,
    interest_old: f32,
    attack_ticks: i32,
    stunned_ticks: i32,
    roar_ticks: i32,
    offer_flower_ticks: i32,
    tendril_ticks: i32,
    tendril_ticks_old: i32,
    heart_ticks: i32,
    heart_ticks_old: i32,
    wiggle_ticks: i32,
    swim: SwimAmount,
    elytra: [f32; 3],
    elytra_old: [f32; 3],
    use_ticks: i32,
    crouch: f32,
    crouch_old: f32,
    bear_stand: f32,
    bear_stand_old: f32,
    panda: [f32; 3],
    panda_old: [f32; 3],
    cat: [f32; 3],
    cat_old: [f32; 3],
    horse_eat: f32,
    horse_eat_old: f32,
    mouth_anim: f32,
    mouth_anim_old: f32,
    tail_counter: i32,
    fall_fly_ticks: u32,
    cloak: Option<Box<Cloak>>,
    tentacle_speed: f32,
    tentacle_movement: f32,
    tentacle_angle: f32,
    tentacle_angle_old: f32,
    squid_x_rot: f32,
    squid_x_rot_old: f32,
    squid_z_rot: f32,
    squid_z_rot_old: f32,
    squid_rotate_speed: f32,
    cube_fuse: i32,
    cube_max_fuse: i32,
    squish: f32,
    squish_old: f32,
    target_squish: f32,
    was_on_ground: bool,
    tail_anim: f32,
    tail_anim_old: f32,
    tail_anim_speed: f32,
    spikes_anim: f32,
    spikes_anim_old: f32,
    guardian_attack_time: i32,
    minecart_fuse: i32,
    flap_time: f32,
    flap_time_old: f32,
    flap: f32,
    flap_old: f32,
    flap_speed: f32,
    flap_speed_old: f32,
    flapping: f32,
    bee_roll: f32,
    bee_roll_old: f32,
    axolotl: [i32; 4],
    axolotl_old: [i32; 4],
    roll_counter: i32,
    jump_ticks: i32,
    jump_duration: i32,
    lowering_head: bool,
    lower_head_ticks: i32,
    holding_ticks: f32,
    holding_ticks_old: f32,
    dancing_ticks: f32,
    spinning_ticks: f32,
    spinning_ticks_old: f32,
    spinning: bool,
    dash_cooldown: i32,
    dash_old: bool,
    shake_time: i32,
    was_in_ground: bool,
    fangs_started: bool,
    fangs_life: i32,
    head_y_rots: [f32; 2],
    head_y_rots_old: [f32; 2],
    head_x_rots: [f32; 2],
    head_x_rots_old: [f32; 2],
    dragon: Option<Box<DragonAnim>>,
    anim: [AnimationState; anim_slot::COUNT],
    idle_timeout: i32,
    idle_start_tick: i32,
    invulnerable_ticks: i32,
    teardown_ticks: i32,
    next_flicker_time: i32,
    eyes_glowing: bool,
    in_state_ticks: i64,
    peek_received: bool,
}

impl KindAnim {
    const EMPTY: KindAnim = KindAnim {
        attach_pos: None,
        teleport_interp: 0,
        swell: 0.0,
        swell_old: 0.0,
        peek: 0.0,
        peek_old: 0.0,
        jump: 0.0,
        jump_old: 0.0,
        swell_counter: 0,
        paddle: [0.0; 2],
        paddle_old: [0.0; 2],
        bubble_multiplier: 0.0,
        bubble_angle: 0.0,
        bubble_angle_old: 0.0,
        vehicle_hurt: 0,
        vehicle_damage: 0.0,
        out_of_control_ticks: 0.0,
        eat_ticks: 0,
        wet: false,
        shaking: false,
        shake_anim: 0.0,
        shake_anim_old: 0.0,
        interest: 0.0,
        interest_old: 0.0,
        attack_ticks: 0,
        stunned_ticks: 0,
        roar_ticks: 0,
        offer_flower_ticks: 0,
        tendril_ticks: 0,
        tendril_ticks_old: 0,
        heart_ticks: 0,
        heart_ticks_old: 0,
        wiggle_ticks: 0,
        swim: SwimAmount::new(),
        elytra: [0.0; 3],
        elytra_old: [0.0; 3],
        use_ticks: 0,
        crouch: 0.0,
        crouch_old: 0.0,
        bear_stand: 0.0,
        bear_stand_old: 0.0,
        panda: [0.0; 3],
        panda_old: [0.0; 3],
        cat: [0.0; 3],
        cat_old: [0.0; 3],
        horse_eat: 0.0,
        horse_eat_old: 0.0,
        mouth_anim: 0.0,
        mouth_anim_old: 0.0,
        tail_counter: 0,
        fall_fly_ticks: 0,
        cloak: None,
        tentacle_speed: 0.0,
        tentacle_movement: 0.0,
        tentacle_angle: 0.0,
        tentacle_angle_old: 0.0,
        squid_x_rot: 0.0,
        squid_x_rot_old: 0.0,
        squid_z_rot: 0.0,
        squid_z_rot_old: 0.0,
        squid_rotate_speed: 0.0,
        cube_fuse: -1,
        cube_max_fuse: -1,
        squish: 0.0,
        squish_old: 0.0,
        target_squish: 0.0,
        was_on_ground: false,
        tail_anim: 0.0,
        tail_anim_old: 0.0,
        tail_anim_speed: 0.0,
        spikes_anim: 0.0,
        spikes_anim_old: 0.0,
        guardian_attack_time: 0,
        minecart_fuse: -1,
        flap_time: 0.0,
        flap_time_old: 0.0,
        flap: 0.0,
        flap_old: 0.0,
        flap_speed: 0.0,
        flap_speed_old: 0.0,
        flapping: 0.0,
        bee_roll: 0.0,
        bee_roll_old: 0.0,
        axolotl: [0; 4],
        axolotl_old: [0; 4],
        roll_counter: 0,
        jump_ticks: 0,
        jump_duration: 0,
        lowering_head: false,
        lower_head_ticks: 0,
        holding_ticks: 0.0,
        holding_ticks_old: 0.0,
        dancing_ticks: 0.0,
        spinning_ticks: 0.0,
        spinning_ticks_old: 0.0,
        spinning: false,
        dash_cooldown: 0,
        dash_old: false,
        shake_time: 0,
        was_in_ground: false,
        fangs_started: false,
        fangs_life: 0,
        head_y_rots: [0.0; 2],
        head_y_rots_old: [0.0; 2],
        head_x_rots: [0.0; 2],
        head_x_rots_old: [0.0; 2],
        dragon: None,
        anim: [AnimationState::new(); anim_slot::COUNT],
        idle_timeout: 0,
        idle_start_tick: 0,
        invulnerable_ticks: 0,
        teardown_ticks: 0,
        next_flicker_time: 0,
        eyes_glowing: false,
        in_state_ticks: 0,
        peek_received: false,
    };
}

static EMPTY_KIND_ANIM: KindAnim = KindAnim::EMPTY;

fn has_kind_state(kind: EntityKind) -> bool {
    !is_display(kind)
        && !matches!(
            kind,
            EntityKind::Tnt
                | EntityKind::FallingBlock
                | EntityKind::Item
                | EntityKind::ExperienceOrb
        )
}

fn tick_animation_states(
    kind: EntityKind,
    k: &mut KindAnim,
    rng: &mut JavaRandom,
    input: &TickInput,
    tick: i32,
    walk_moving: bool,
    axolotl_moving: bool,
) {
    match kind {
        EntityKind::Breeze => {
            use crate::entities::state::anim_slot::breeze as s;
            if input.pose == Pose::LongJumping {
                k.anim[s::LONG_JUMP].start_if_stopped(tick);
            }
            k.anim[s::IDLE].start_if_stopped(tick);
            if input.pose != Pose::Sliding && k.anim[s::SLIDE].is_started() {
                k.anim[s::SLIDE_BACK].start(tick);
                k.anim[s::SLIDE].stop();
            }
        }
        EntityKind::Creaking => {
            use crate::entities::state::anim_slot::creaking as s;
            k.invulnerable_ticks = (k.invulnerable_ticks - 1).max(0);
            k.anim[s::ATTACK].animate_when(k.attack_ticks > 0, tick);
            k.anim[s::INVULNERABILITY].animate_when(k.invulnerable_ticks > 0, tick);
            k.anim[s::DEATH].animate_when(input.shared.tearing_down, tick);
            if input.dead {
                k.teardown_ticks += 1;
            }
            let time = k.teardown_ticks;
            if time > k.next_flicker_time {
                let (min, max) = if k.eyes_glowing {
                    (2, 8)
                } else {
                    (time / 4, time / 2)
                };
                k.next_flicker_time = time + min + rng.next_int((max - min + 1) as u32) as i32;
                k.eyes_glowing = !k.eyes_glowing;
            }
        }
        EntityKind::Rabbit => {
            use crate::entities::state::anim_slot::rabbit as s;
            if k.idle_timeout <= 0 && input.leash_holder.is_none() && !input.no_ai {
                k.idle_timeout = rng.next_int(40) as i32 + 180;
                k.anim[s::IDLE_HEAD_TILT].start(tick);
            } else if k.jump_ticks > 0 {
                k.anim[s::HOP].start_if_stopped(tick);
                k.anim[s::IDLE_HEAD_TILT].stop();
            } else {
                k.idle_timeout -= 1;
                k.anim[s::HOP].stop();
            }
        }
        EntityKind::Armadillo => {
            use crate::entities::state::anim_slot::armadillo as s;
            match input.shared.armadillo_state {
                0 => {
                    k.anim[s::ROLL_OUT].stop();
                    k.anim[s::ROLL_UP].stop();
                    k.anim[s::PEEK].stop();
                }
                1 => {
                    k.anim[s::ROLL_OUT].stop();
                    k.anim[s::ROLL_UP].start_if_stopped(tick);
                    k.anim[s::PEEK].stop();
                }
                2 => {
                    k.anim[s::ROLL_OUT].stop();
                    k.anim[s::ROLL_UP].stop();
                    if k.peek_received {
                        k.anim[s::PEEK].stop();
                        k.peek_received = false;
                    }
                    if k.in_state_ticks == 0 {
                        k.anim[s::PEEK].start(tick);
                        k.anim[s::PEEK].fast_forward(ARMADILLO_SCARED_DURATION, 1.0);
                    } else {
                        k.anim[s::PEEK].start_if_stopped(tick);
                    }
                }
                3 => {
                    k.anim[s::ROLL_OUT].start_if_stopped(tick);
                    k.anim[s::ROLL_UP].stop();
                    k.anim[s::PEEK].stop();
                }
                _ => {}
            }
            k.in_state_ticks += 1;
        }
        EntityKind::CopperGolem if !input.no_ai => {
            use crate::entities::state::anim_slot::copper_golem as s;
            let interactions = [
                s::INTERACTION_GET_ITEM,
                s::INTERACTION_GET_NO_ITEM,
                s::INTERACTION_DROP_ITEM,
                s::INTERACTION_DROP_NO_ITEM,
            ];
            let state = usize::from(input.shared.copper_golem_state);
            if state == 0 {
                for slot in interactions {
                    k.anim[slot].stop();
                }
                if k.idle_start_tick == tick {
                    k.anim[s::IDLE].start(tick);
                } else if k.idle_start_tick == 0 {
                    k.idle_start_tick = tick + 200 + rng.next_int(40) as i32;
                }
                if tick == k.idle_start_tick + 10 {
                    k.idle_start_tick = 0;
                }
            } else if let Some(&active) = interactions.get(state - 1) {
                k.anim[s::IDLE].stop();
                k.idle_start_tick = 0;
                for slot in interactions {
                    if slot != active {
                        k.anim[slot].stop();
                    }
                }
                k.anim[active].start_if_stopped(tick);
            }
        }
        EntityKind::Camel | EntityKind::CamelHusk => {
            use crate::entities::state::anim_slot::camel as s;
            if k.idle_timeout <= 0 {
                k.idle_timeout = rng.next_int(40) as i32 + 80;
                k.anim[s::IDLE].start(tick);
            } else {
                k.idle_timeout -= 1;
            }
            let (sitting, pose_time) = input.camel_pose;
            let visually_sitting = (pose_time < 0) != sitting;
            let transition_ticks = if sitting { 40 } else { 52 };
            let in_transition = pose_time < transition_ticks;
            let sitting_down = sitting && (0..40).contains(&pose_time);
            if visually_sitting {
                k.anim[s::SIT_UP].stop();
                k.anim[s::DASH].stop();
                if sitting_down {
                    k.anim[s::SIT].start_if_stopped(tick);
                    k.anim[s::SIT_POSE].stop();
                } else {
                    k.anim[s::SIT].stop();
                    k.anim[s::SIT_POSE].start_if_stopped(tick);
                }
            } else {
                k.anim[s::SIT].stop();
                k.anim[s::SIT_POSE].stop();
                k.anim[s::DASH].animate_when(input.shared.dash, tick);
                k.anim[s::SIT_UP].animate_when(in_transition && pose_time >= 0, tick);
            }
        }
        EntityKind::Axolotl if input.shared.is_baby => {
            use crate::entities::state::anim_slot::axolotl as s;
            let in_water = input.is_in_water;
            let on_ground = input.on_ground;
            let solo = if input.playing_dead {
                s::PLAY_DEAD
            } else if axolotl_moving {
                if in_water && !on_ground {
                    s::SWIM
                } else if !in_water && on_ground {
                    s::WALK
                } else {
                    s::WALK_UNDER_WATER
                }
            } else if in_water && !on_ground {
                s::IDLE_UNDER_WATER
            } else if in_water && on_ground {
                s::IDLE_UNDER_WATER_ON_GROUND
            } else {
                s::IDLE_ON_GROUND
            };
            for slot in [
                s::SWIM,
                s::WALK,
                s::WALK_UNDER_WATER,
                s::IDLE_UNDER_WATER,
                s::IDLE_UNDER_WATER_ON_GROUND,
                s::IDLE_ON_GROUND,
                s::PLAY_DEAD,
            ] {
                if slot == solo {
                    k.anim[slot].start_if_stopped(tick);
                } else {
                    k.anim[slot].stop();
                }
            }
        }
        EntityKind::Frog => {
            k.anim[anim_slot::frog::SWIM_IDLE]
                .animate_when(input.is_in_water && !walk_moving, tick);
        }
        EntityKind::Bat => {
            use crate::entities::state::anim_slot::bat as s;
            if input.shared.resting {
                k.anim[s::FLY].stop();
                k.anim[s::REST].start_if_stopped(tick);
            } else {
                k.anim[s::REST].stop();
                k.anim[s::FLY].start_if_stopped(tick);
            }
        }
        _ => {}
    }
}

#[derive(Clone, Debug)]
struct Sampled {
    shared: std::sync::Arc<ExtrasShared>,
    eating: bool,
    paddling_left: bool,
    paddling_right: bool,
    on_ground: bool,
    scale: f32,
    bounding_box_width: f32,
    bounding_box_height: f32,
    eye_height: f32,
    is_invisible: bool,
    is_in_water: bool,
    is_shaking: bool,
    is_auto_spin_attack: bool,
    display_fire: bool,
    pose: Pose,
    bed_orientation: Option<Direction>,
    leash_holder: Option<i32>,
    outline: u32,
    attack_target: Option<TargetBody>,
}

impl Sampled {
    fn from_input(input: &TickInput) -> Sampled {
        Sampled {
            shared: input.shared.clone(),
            eating: input.eating,
            paddling_left: input.paddling_left,
            paddling_right: input.paddling_right,
            on_ground: input.on_ground,
            scale: input.scale,
            bounding_box_width: input.bounding_box_width,
            bounding_box_height: input.bounding_box_height,
            eye_height: input.eye_height,
            is_invisible: input.is_invisible,
            is_in_water: input.is_in_water,
            is_shaking: input.is_shaking,
            is_auto_spin_attack: input.is_auto_spin_attack,
            display_fire: input.display_fire,
            pose: input.pose,
            bed_orientation: input.bed_orientation,
            leash_holder: input.leash_holder,
            outline: input.outline,
            attack_target: input.attack_target,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct SeatBody {
    pub pos: [f64; 3],
    pub y_rot: f32,
    pub scale: f64,
    pub width: f64,
    pub height: f64,
    pub stand: f32,
}

pub(crate) struct BlockDisplay<'a> {
    pub block: u32,
    pub state: &'a std::sync::Arc<super::display::RenderState>,
    pub key: DisplayGroup,
    pub plain: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct DisplayGroup {
    pos: [[u64; 3]; 2],
    yaw: [u32; 2],
    pitch: [u32; 2],
    frozen: bool,
    billboard: u8,
    view_range: u32,
    size: [u32; 2],
    brightness: i32,
    eye_height: u32,
}

#[derive(Clone, Debug)]
pub struct EntityAnim {
    pub id: i32,
    pub kind: EntityKind,
    core: LivingCore,
    is_living: bool,
    motion: Motion,
    body: Body,
    rest_memo: RestMemo,
    velocity_seq: u64,
    vehicle_body_rot: Option<(f32, f32)>,
    ticks: u32,
    kinetic_hit_at: Option<u32>,
    rng: JavaRandom,
    speed_sqr: f32,
    sampled: Sampled,
    started: bool,
    kind_state: Option<Box<KindAnim>>,
    rails: Option<Box<RailPatch>>,
    new_cart: bool,
    cart_lerp: Option<Box<LerpView>>,
    cart_ride: Option<Box<CartRide>>,
    frozen: bool,
    display: Option<Box<DisplayAnim>>,
    walked: bool,
}

impl EntityAnim {
    pub(crate) fn pose(&mut self) -> Option<crate::client::tracking::Pose<'_>> {
        crate::client::tracking::Pose::of_core(&mut self.core)
    }

    pub fn kinetic_hit(&mut self) -> Option<azalea_registry::builtin::SoundEvent> {
        if self.kinetic_hit_at.is_some_and(|at| {
            self.ticks.wrapping_sub(at) <= crate::items::kinetic::HIT_FEEDBACK_TICKS
        }) {
            return None;
        }
        self.kinetic_hit_at = Some(self.ticks);
        let shared = &self.sampled.shared;
        if !shared.using_item {
            return None;
        }
        let item = if shared.use_offhand {
            &shared.off_hand
        } else {
            &shared.main_hand
        };
        item.kinetic.and_then(|k| k.hit_sound)
    }

    pub fn new(id: i32, kind: EntityKind) -> EntityAnim {
        let mut rng = JavaRandom::new(id as i64);
        let tentacle_speed = 1.0 / (rng.next_f32() + 1.0) * 0.2;
        let tail_anim = rng.next_f32();
        let idle_timeout = if matches!(kind, EntityKind::Rabbit) {
            rng.next_int(40) as i32 + 180
        } else {
            0
        };
        EntityAnim {
            id,
            kind,
            core: LivingCore::default(),
            is_living: false,
            motion: Motion::for_kind(kind),
            body: Body {
                acceleration_power: super::physics::INITIAL_ACCELERATION_POWER,
                ..Body::default()
            },
            rest_memo: RestMemo::default(),
            velocity_seq: 0,
            vehicle_body_rot: None,
            ticks: 0,
            kinetic_hit_at: None,
            rng,
            speed_sqr: 0.0,
            sampled: Sampled::from_input(&TickInput::new()),
            started: false,
            kind_state: has_kind_state(kind).then(|| {
                Box::new(KindAnim {
                    wiggle_ticks: WIGGLE_TICKS,
                    tentacle_speed,
                    tail_anim,
                    tail_anim_old: tail_anim,
                    flapping: 1.0,
                    fangs_life: EVOKER_FANGS_LIFE,
                    idle_timeout,
                    dragon: matches!(kind, EntityKind::EnderDragon)
                        .then(|| Box::new(DragonAnim::new())),
                    ..KindAnim::EMPTY
                })
            }),
            rails: None,
            new_cart: false,
            cart_lerp: None,
            cart_ride: None,
            frozen: false,
            display: is_display(kind).then(|| Box::new(DisplayAnim::new())),
            walked: false,
        }
    }

    pub(crate) fn start_display(
        &mut self,
        handler: &Interpolation,
        (pos, y_rot, x_rot): ([f64; 3], f32, f32),
        old: ([f64; 3], f32, f32),
    ) {
        if self.started {
            return;
        }
        let core = &mut self.core;
        core.start(pos, y_rot, x_rot, y_rot, Some(handler.clone()));
        (core.pos_old, core.y_rot_old, core.x_rot_old) = old;
        core.body_rot_old = core.y_rot_old;
        core.head_rot_old = core.y_rot_old;
        self.started = true;
        self.walked = true;
    }

    pub fn is_started(&self) -> bool {
        self.started
    }

    pub(crate) fn set_display(&mut self, anim: &DisplayAnim) {
        if let Some(display) = self.display.as_deref_mut() {
            display.clone_from(anim);
        }
    }

    pub(crate) fn display_state(
        &self,
        frame: f32,
    ) -> Option<(&std::sync::Arc<super::display::RenderState>, f32)> {
        self.display
            .as_deref()?
            .render_state(self.own_partial(frame))
    }

    pub(crate) fn block_display(&self) -> Option<BlockDisplay<'_>> {
        if self.kind != EntityKind::BlockDisplay {
            return None;
        }
        let shared = self.shared();
        let display = shared.display.as_deref()?;
        let upside_down = matches!(shared.name.as_deref(), Some("Dinnerbone" | "Grumm"));
        Some(BlockDisplay {
            block: shared.display_block?,
            state: self.display_state(0.0)?.0,
            key: DisplayGroup {
                pos: [self.core.pos_old, self.core.pos].map(|p| p.map(f64::to_bits)),
                yaw: [self.core.body_rot_old, self.core.body_rot].map(f32::to_bits),
                pitch: [self.core.x_rot_old, self.core.x_rot].map(f32::to_bits),
                frozen: self.frozen,
                billboard: display.billboard as u8,
                view_range: display.view_range.to_bits(),
                size: [display.width, display.height].map(f32::to_bits),
                brightness: shared.brightness_override,
                eye_height: self.sampled.eye_height.to_bits(),
            },
            plain: self.sampled.outline == 0
                && !self.sampled.display_fire
                && !self.core.has_red_overlay()
                && !upside_down,
        })
    }

    pub(crate) fn display_placement(&self, frame: f32) -> ([f64; 3], f32, f32) {
        let partial = self.own_partial(frame);
        (
            self.core.position(partial),
            rot_lerp(partial, self.core.body_rot_old, self.core.body_rot),
            lerp(partial, self.core.x_rot_old, self.core.x_rot),
        )
    }

    #[cfg(test)]
    pub(crate) fn test_block_display(
        id: i32,
        pos: [f64; 3],
        block: u32,
        outline: u32,
    ) -> EntityAnim {
        let mut anim = EntityAnim::new(id, EntityKind::BlockDisplay);
        anim.core.pos_old = pos;
        anim.core.pos = pos;
        anim.sampled.outline = outline;
        let shared = std::sync::Arc::make_mut(&mut anim.sampled.shared);
        shared.display_block = Some(block);
        shared.display = Some(Box::default());
        let mut tracked = super::display::Tracked::new(0);
        tracked.tick(1);
        anim.set_display(tracked.anim());
        anim
    }

    pub fn set_frozen(&mut self, frozen: bool) {
        self.frozen = frozen;
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    fn own_partial(&self, partial: f32) -> f32 {
        if self.frozen { 1.0 } else { partial }
    }

    pub fn body_rot_pair(&self) -> (f32, f32) {
        self.core.body_rot_pair()
    }

    pub fn is_living(&self) -> bool {
        self.is_living
    }

    pub fn set_vehicle_body_rot(&mut self, pair: Option<(f32, f32)>) {
        self.vehicle_body_rot = pair;
    }

    pub fn refresh_snapshot(&mut self, src: &EntityAnim) {
        let EntityAnim {
            id,
            kind,
            core,
            is_living,
            motion,
            body,
            rest_memo: _,
            velocity_seq,
            vehicle_body_rot,
            ticks,
            kinetic_hit_at,
            rng,
            speed_sqr,
            sampled,
            started,
            kind_state,
            rails,
            new_cart,
            cart_lerp,
            cart_ride,
            frozen,
            display,
            walked,
        } = src;
        self.id = *id;
        self.kind = *kind;
        self.core.clone_from(core);
        self.is_living = *is_living;
        self.motion = *motion;
        self.body = *body;
        self.velocity_seq = *velocity_seq;
        self.vehicle_body_rot = *vehicle_body_rot;
        self.ticks = *ticks;
        self.kinetic_hit_at = *kinetic_hit_at;
        self.rng = *rng;
        self.speed_sqr = *speed_sqr;
        self.sampled.clone_from(sampled);
        self.started = *started;
        self.kind_state.clone_from(kind_state);
        self.rails.clone_from(rails);
        self.new_cart = *new_cart;
        self.cart_lerp.clone_from(cart_lerp);
        self.cart_ride.clone_from(cart_ride);
        self.frozen = *frozen;
        self.display.clone_from(display);
        self.walked = *walked;
    }

    pub(crate) fn set_cart_lerp(&mut self, view: Option<&LerpView>) {
        match (view, &mut self.cart_lerp) {
            (Some(view), Some(held)) => **held = view.clone(),
            (view, slot) => *slot = view.map(|v| Box::new(v.clone())),
        }
    }

    pub(crate) fn cart_ride(&self) -> Option<CartRide> {
        let view = self.cart_lerp.as_deref()?;
        Some(CartRide {
            view: view.clone(),
            pos_old: self.core.pos_old,
            pos: self.core.pos,
        })
    }

    pub(crate) fn set_cart_ride(&mut self, ride: Option<CartRide>) {
        self.cart_ride = ride.map(Box::new);
    }

    fn solve_body_rot(&self, head_rot: f32, partial: f32) -> f32 {
        let Some((old, new)) = self.vehicle_body_rot.filter(|_| self.is_living) else {
            return rot_lerp(partial, self.core.body_rot_old, self.core.body_rot);
        };
        let mount = rot_lerp(partial, old, new);
        let head_diff = wrap_degrees(head_rot - mount).clamp(-85.0, 85.0);
        let body_rot = head_rot - head_diff;
        if head_diff.abs() > MAX_HEAD_ROTATION {
            body_rot + head_diff * 0.2
        } else {
            body_rot
        }
    }

    fn handle_movement_packets(&mut self, input: &TickInput) -> Option<([f64; 3], f32, f32)> {
        let deferred = self
            .core
            .handle_movement_packets(input.pos, input.y_rot, input.x_rot)
            .map(|(pos, y_rot, x_rot)| (pos, y_rot % 360.0, x_rot % 360.0));

        if self.is_living
            && let Some(head_rot) = input.head_rot
        {
            self.core.rotate_head(head_rot, true);
        }
        deferred
    }

    fn set_pos(&mut self, pos: [f64; 3], is_passenger: bool) {
        if !matches!(self.kind, EntityKind::Shulker) {
            self.core.pos = pos;
            return;
        }
        let old_block = block_pos(self.core.pos);
        self.core.pos = if is_passenger {
            pos
        } else {
            [
                pos[0].floor() + 0.5,
                (pos[1] + 0.5).floor(),
                pos[2].floor() + 0.5,
            ]
        };
        if self.ticks == 0 {
            return;
        }
        let new_block = block_pos(self.core.pos);
        let slid = new_block != old_block && !is_passenger;
        if let Some(k) = self.kind_state.as_deref_mut()
            && slid
            && Some(new_block) != k.attach_pos
        {
            k.attach_pos = Some(old_block);
            k.teleport_interp = SHULKER_TELEPORT_TICKS;
            self.core.pos_old = self.core.pos;
        }
    }

    #[cfg(test)]
    pub fn tick(&mut self, input: TickInput) {
        self.tick_in(&input, &super::physics::Void);
    }

    pub fn tick_in(&mut self, input: &TickInput, level: &dyn Level) {
        self.start(input);
        self.cart_ride = None;
        let cart_step = self.cart_lerp.as_deref().and_then(|view| view.sample(1.0));

        self.synced_data_updated(input);

        let correction = if input.driven {
            if let Some(interp) = self.core.interp.as_mut() {
                interp.cancel();
            }
            None
        } else {
            self.handle_movement_packets(input)
        };
        let correction = correction.filter(|_| cart_step.is_none());

        self.correct(correction, input);
        self.take_velocity(input);

        self.tick_started(input, level, cart_step);
    }

    pub fn tick_frozen(&mut self, input: &TickInput, level: &dyn Level) {
        self.start(input);
        self.walked = false;
        if !input.is_passenger {
            self.cart_ride = None;
        }
        self.synced_data_updated(input);
        let correction = self.handle_movement_packets(input);
        self.correct(correction, input);
        self.take_velocity(input);
        if let Some(k) = self.kind_state.as_deref_mut() {
            vehicle_synced(k, &self.sampled.shared, &input.shared);
            fuse_synced(k, input);
            dash_synced(k, input, self.ticks == 0);
            if input.shared.in_ground {
                self.body.in_ground = true;
            } else if k.was_in_ground {
                self.body.in_ground = false;
            }
            in_ground_synced(k, input, self.ticks == 0);
        }
        self.square_to_yaw();
        self.capture_rails(level);
        self.sampled = Sampled::from_input(input);
    }

    fn correct(&mut self, correction: Option<([f64; 3], f32, f32)>, input: &TickInput) {
        if let Some((pos, y_rot, x_rot)) = correction {
            self.set_pos(pos, input.is_passenger);
            self.core.y_rot = y_rot;
            self.core.x_rot = x_rot;
        }
    }

    fn take_velocity(&mut self, input: &TickInput) {
        if let Some((velocity, seq)) = input.velocity
            && seq != self.velocity_seq
        {
            self.velocity_seq = seq;
            self.body.velocity = velocity;
        }
    }

    fn square_to_yaw(&mut self) {
        if !self.is_living {
            self.core.body_rot = self.core.y_rot;
            self.core.head_rot = self.core.y_rot;
        }
    }

    fn capture_rails(&mut self, level: &dyn Level) {
        if self.new_cart {
            self.rails = None;
        } else if is_minecart(self.kind) {
            match (
                RailPatch::capture(level, self.core.pos_old, self.core.pos),
                &mut self.rails,
            ) {
                (Some(patch), Some(held)) => **held = patch,
                (patch, slot) => *slot = patch.map(Box::new),
            }
        }
    }

    fn start(&mut self, input: &TickInput) {
        if !self.started {
            self.is_living = input.is_living;
            self.core.start(
                input.pos,
                input.y_rot,
                input.x_rot,
                if input.is_living {
                    input.head_rot.unwrap_or(input.y_rot)
                } else {
                    input.y_rot
                },
                interpolation_for(self.kind, input.is_living),
            );
            if self.kind == EntityKind::Shulker {
                self.core.body_rot = 0.0;
            }
            self.set_pos(input.pos, input.is_passenger);
            self.core.pos_old = self.core.pos;
            if let Some(k) = self.kind_state.as_deref_mut() {
                k.peek = input.peek_target;
            }
            self.new_cart =
                is_minecart(self.kind) && crate::client::tracking::minecart_improvements();
            self.started = true;
        }

        if is_minecart(self.kind) {
            let new_cart = crate::client::tracking::minecart_improvements();
            if new_cart != self.new_cart {
                self.new_cart = new_cart;
                self.core.interp = interpolation_for(self.kind, self.is_living);
            }
            if !new_cart {
                self.cart_lerp = None;
            }
        }
    }

    fn tick_started(
        &mut self,
        input: &TickInput,
        level: &dyn Level,
        cart_step: Option<crate::util::minecart_lerp::Step>,
    ) {
        let walked = std::mem::take(&mut self.walked);
        if !walked {
            self.core.latch();
        }
        if self.display.is_some() {
            self.core.body_rot_old = self.core.y_rot_old;
            self.core.head_rot_old = self.core.y_rot_old;
        }
        if let Some(k) = self.kind_state.as_deref_mut() {
            k.swell_old = k.swell;
            k.peek_old = k.peek;
            k.jump_old = k.jump;
            k.paddle_old = k.paddle;
        }
        if !walked {
            self.core.step_interpolation();
        }

        if input.driven {
            self.set_pos(input.pos, input.is_passenger);
            self.core.y_rot = input.y_rot;
            self.core.x_rot = input.x_rot;
            if self.is_living {
                self.core.body_rot = input.y_rot;
                self.core.rotate_head(input.y_rot, false);
            }
        }

        if let Some(step) = cart_step {
            self.set_pos(step.pos, input.is_passenger);
            self.core.y_rot = step.y_rot;
            self.core.x_rot = step.x_rot.clamp(-90.0, 90.0);
        }

        if self.motion != Motion::Server && input.simulate {
            if input.shared.in_ground {
                self.body.in_ground = true;
            } else if self.k().was_in_ground {
                self.body.in_ground = false;
            }
            let shape = Shape {
                width: input.bounding_box_width as f64,
                height: input.bounding_box_height as f64,
                in_water: input.is_in_water,
                in_lava: input.is_in_lava,
                ticks: self.ticks,
                id: self.id,
            };
            self.body.shot_at_angle = input.shared.shot_at_angle;
            if self.motion == Motion::Rocket && input.attached_to.is_some() {
                if let Some(attach) = input.attach {
                    self.core.pos = attach.pos;
                    self.body.velocity = attach.velocity;
                }
            } else {
                self.core.pos = super::physics::step(
                    self.motion,
                    self.core.pos,
                    &mut self.body,
                    &mut self.rest_memo,
                    &shape,
                    level,
                );
            }
            if self.motion == Motion::Rocket {
                self.rocket_rotation();
            }
        }

        self.square_to_yaw();
        self.capture_rails(level);

        if let Some(k) = self.kind_state.as_deref_mut() {
            if k.teleport_interp > 0 {
                k.teleport_interp -= 1;
            } else {
                k.attach_pos = None;
            }

            if !input.dead {
                let dir = if input.ignited { 1 } else { input.swell_dir };
                k.swell_counter = (k.swell_counter + dir).clamp(0, MAX_SWELL);
            }
            k.swell = k.swell_counter as f32 / (MAX_SWELL - 2) as f32;

            if k.peek > input.peek_target {
                k.peek = crate::util::mth::clamp(k.peek - 0.05, input.peek_target, 1.0);
            } else if k.peek < input.peek_target {
                k.peek = crate::util::mth::clamp(k.peek + 0.05, 0.0, input.peek_target);
            }

            k.jump = stand_anim_step(k.jump, input.shared.rearing);

            for (i, paddling) in [input.paddling_left, input.paddling_right]
                .into_iter()
                .enumerate()
            {
                if paddling {
                    k.paddle[i] += PADDLE_STEP;
                } else {
                    k.paddle[i] = 0.0;
                }
            }

            if crate::play::riding::Hull::of(self.kind).is_some() {
                k.out_of_control_ticks = if input.shared.under_water {
                    k.out_of_control_ticks + 1.0
                } else {
                    0.0
                };
            }

            vehicle_synced(k, &self.sampled.shared, &input.shared);
            if k.vehicle_hurt > 0 {
                k.vehicle_hurt -= 1;
            }
            if k.vehicle_damage > 0.0 {
                k.vehicle_damage -= 1.0;
            }

            let step = if input.shared.bubble_time > 0.0 {
                0.05
            } else {
                -0.1
            };
            k.bubble_multiplier = (k.bubble_multiplier + step).clamp(0.0, 1.0);
            k.bubble_angle_old = k.bubble_angle;
            k.bubble_angle = 10.0 * (0.5 * self.ticks as f64).sin() as f32 * k.bubble_multiplier;

            if k.eat_ticks > 0 {
                k.eat_ticks -= 1;
            }

            k.interest_old = k.interest;
            let interest_target = if input.shared.interested { 1.0 } else { 0.0 };
            k.interest += (interest_target - k.interest) * 0.4;

            k.shake_anim_old = k.shake_anim;
            if input.dead {
                k.wet = false;
                k.shaking = false;
                k.shake_anim = 0.0;
                k.shake_anim_old = 0.0;
            } else if input.is_in_water {
                k.wet = true;
            } else if k.shaking {
                k.shake_anim += 0.05;
                if k.shake_anim_old >= 2.0 {
                    k.wet = false;
                    k.shaking = false;
                    k.shake_anim = 0.0;
                    k.shake_anim_old = 0.0;
                }
            }

            k.attack_ticks = (k.attack_ticks - 1).max(0);
            k.roar_ticks = (k.roar_ticks - 1).max(0);
            if k.stunned_ticks > 0 {
                k.stunned_ticks -= 1;
                if k.stunned_ticks == 0 {
                    k.roar_ticks = 20;
                }
            }
            k.offer_flower_ticks = (k.offer_flower_ticks - 1).max(0);

            let heart_beat_delay = 40
                - ((input.shared.anger_level as f32 / WARDEN_ANGRY_ANGER).clamp(0.0, 1.0) * 30.0)
                    .floor() as u32;
            if self.ticks % heart_beat_delay.max(1) == 0 {
                k.heart_ticks = 10;
            }
            k.tendril_ticks_old = k.tendril_ticks;
            k.tendril_ticks = (k.tendril_ticks - 1).max(0);
            k.heart_ticks_old = k.heart_ticks;
            k.heart_ticks = (k.heart_ticks - 1).max(0);

            k.wiggle_ticks = (k.wiggle_ticks + 1).min(WIGGLE_TICKS);

            k.swim.tick(input.pose == Pose::Swimming);

            k.elytra_old = k.elytra;
            let step = [
                self.core.pos[0] - self.core.pos_old[0],
                self.core.pos[1] - self.core.pos_old[1],
                self.core.pos[2] - self.core.pos_old[2],
            ];
            crate::entities::models::humanoid::elytra::tick_angles(
                &mut k.elytra,
                input.shared.fall_flying,
                input.pose == Pose::Crouching,
                step,
            );

            if input.shared.using_item {
                k.use_ticks += 1;
            } else {
                k.use_ticks = 0;
            }

            k.crouch_old = k.crouch;
            k.crouch = if input.shared.crouching {
                (k.crouch + 0.2).min(5.0)
            } else {
                0.0
            };

            k.bear_stand_old = k.bear_stand;
            k.bear_stand = if input.shared.standing {
                (k.bear_stand + 1.0).clamp(0.0, 6.0)
            } else {
                (k.bear_stand - 1.0).clamp(0.0, 6.0)
            };

            k.panda_old = k.panda;
            for (slot, active) in k.panda.iter_mut().zip([
                input.shared.sitting,
                input.shared.on_back,
                input.shared.panda_rolling,
            ]) {
                *slot = if active {
                    (*slot + 0.15).min(1.0)
                } else {
                    (*slot - 0.19).max(0.0)
                };
            }

            k.cat_old = k.cat;
            let cat_rates = [(0.15, 0.22), (0.08, 0.13), (0.1, 0.13)];
            let cat_flags = [input.lying, input.lying, input.relax_state_one];
            for ((slot, (up, down)), active) in k.cat.iter_mut().zip(cat_rates).zip(cat_flags) {
                *slot = if active {
                    (*slot + up).min(1.0)
                } else {
                    (*slot - down).max(0.0)
                };
            }

            k.horse_eat_old = k.horse_eat;
            if input.shared.rearing {
                k.horse_eat = 0.0;
                k.horse_eat_old = 0.0;
            } else if input.eating {
                k.horse_eat = (k.horse_eat + (1.0 - k.horse_eat) * 0.4 + 0.05).min(1.0);
            } else {
                k.horse_eat = (k.horse_eat + (0.0 - k.horse_eat) * 0.4 - 0.05).max(0.0);
            }

            k.mouth_anim_old = k.mouth_anim;
            if input.open_mouth {
                k.mouth_anim = (k.mouth_anim + (1.0 - k.mouth_anim) * 0.7 + 0.05).min(1.0);
            } else {
                k.mouth_anim = (k.mouth_anim + (0.0 - k.mouth_anim) * 0.7 - 0.05).max(0.0);
            }

            match self.kind {
                EntityKind::Horse
                | EntityKind::Donkey
                | EntityKind::Mule
                | EntityKind::SkeletonHorse
                | EntityKind::ZombieHorse => {
                    if self.rng.next_int(200) == 0 {
                        k.tail_counter = 1;
                    }
                    if k.tail_counter > 0 {
                        k.tail_counter += 1;
                        if k.tail_counter > 8 {
                            k.tail_counter = 0;
                        }
                    }
                }
                EntityKind::Mannequin => {
                    k.fall_fly_ticks = if input.shared.fall_flying {
                        k.fall_fly_ticks + 1
                    } else {
                        0
                    };
                    if input
                        .shared
                        .avatar
                        .as_deref()
                        .is_some_and(|a| a.shown_cape().is_some())
                    {
                        k.cloak.get_or_insert_default().tick(self.core.pos);
                    } else {
                        k.cloak = None;
                    }
                }
                _ => {}
            }
        }

        let vel = [
            (self.core.pos[0] - self.core.pos_old[0]) as f32,
            (self.core.pos[1] - self.core.pos_old[1]) as f32,
            (self.core.pos[2] - self.core.pos_old[2]) as f32,
        ];
        self.speed_sqr = vel[0] * vel[0] + vel[1] * vel[1] + vel[2] * vel[2];
        let horizontal_speed = (vel[0] * vel[0] + vel[2] * vel[2]).sqrt();

        if let Some(k) = self.kind_state.as_deref_mut() {
            k.tentacle_angle_old = k.tentacle_angle;
            k.squid_x_rot_old = k.squid_x_rot;
            k.squid_z_rot_old = k.squid_z_rot;
            k.tentacle_movement += k.tentacle_speed;
            if k.tentacle_movement > std::f32::consts::TAU {
                k.tentacle_movement = std::f32::consts::TAU;
            }
            if input.is_in_water {
                if k.tentacle_movement < std::f32::consts::PI {
                    let scale = k.tentacle_movement / std::f32::consts::PI;
                    k.tentacle_angle =
                        (scale * scale * std::f32::consts::PI).sin() * std::f32::consts::PI * 0.25;
                    if scale > 0.75 {
                        k.squid_rotate_speed = 1.0;
                    } else {
                        k.squid_rotate_speed *= 0.8;
                    }
                } else {
                    k.tentacle_angle = 0.0;
                    k.squid_rotate_speed *= 0.99;
                }
                k.squid_z_rot += std::f32::consts::PI * k.squid_rotate_speed * 1.5;
                k.squid_x_rot +=
                    (-horizontal_speed.atan2(vel[1]).to_degrees() - k.squid_x_rot) * 0.1;
            } else {
                k.tentacle_angle = k.tentacle_movement.sin().abs() * std::f32::consts::PI * 0.25;
                k.squid_x_rot += (-90.0 - k.squid_x_rot) * 0.02;
            }

            fuse_synced(k, input);
            if k.cube_fuse > 0 {
                k.cube_fuse -= 1;
            }

            k.squish_old = k.squish;
            k.squish += (k.target_squish - k.squish) * 0.5;
            if input.on_ground && !k.was_on_ground {
                k.target_squish = -0.5;
            } else if !input.on_ground && k.was_on_ground {
                k.target_squish = 1.0;
            }
            k.was_on_ground = input.on_ground;
            k.target_squish *= match self.kind {
                EntityKind::MagmaCube => 0.9,
                _ => 0.6,
            };

            if !input.dead {
                k.tail_anim_old = k.tail_anim;
                if !input.is_in_water {
                    k.tail_anim_speed = 2.0;
                } else if input.shared.moving {
                    if k.tail_anim_speed < 0.5 {
                        k.tail_anim_speed = 4.0;
                    } else {
                        k.tail_anim_speed += (0.5 - k.tail_anim_speed) * 0.1;
                    }
                } else {
                    k.tail_anim_speed += (0.125 - k.tail_anim_speed) * 0.2;
                }
                k.tail_anim += k.tail_anim_speed;

                k.spikes_anim_old = k.spikes_anim;
                if !input.is_in_water {
                    k.spikes_anim = self.rng.next_f32();
                } else if input.shared.moving {
                    k.spikes_anim += (0.0 - k.spikes_anim) * 0.25;
                } else {
                    k.spikes_anim += (1.0 - k.spikes_anim) * 0.06;
                }

                if input.shared.attack_target != 0
                    && k.guardian_attack_time < guardian_attack_duration(self.kind)
                {
                    k.guardian_attack_time += 1;
                }
            }

            if k.minecart_fuse > 0 {
                k.minecart_fuse -= 1;
            }

            k.flap_time_old = k.flap_time;
            if !input.dead {
                let flap_speed = 0.2 / (horizontal_speed * 10.0 + 1.0) * 2.0f32.powf(vel[1]);
                k.flap_time += if dragon_phase_is_sitting(input.shared.dragon_phase) {
                    0.1
                } else {
                    flap_speed
                };
            }

            if let Some(d) = k.dragon.as_deref_mut() {
                d.dying = input.dead;
                d.egg_y = input.dragon_egg_y;
                if input.dead {
                    d.death_time += 1;
                } else {
                    d.check_crystals(
                        &mut self.rng,
                        self.core.pos_old,
                        input.bounding_box_width,
                        input.bounding_box_height,
                        input.crystals.as_deref().unwrap_or(&[]),
                    );
                    if input.no_ai {
                        k.flap_time = 0.5;
                    } else {
                        d.record(self.core.pos_old[1], wrap_degrees(self.core.y_rot_old));
                    }
                }
            }

            k.flap_old = k.flap;
            k.flap_speed_old = k.flap_speed;
            let wings_out = !input.on_ground
                && !(matches!(self.kind, EntityKind::Parrot) && input.is_passenger);
            let flap_step = if wings_out { 4.0 } else { -1.0 };
            k.flap_speed = (k.flap_speed + flap_step * 0.3).clamp(0.0, 1.0);
            if !input.on_ground && k.flapping < 1.0 {
                k.flapping = 1.0;
            }
            k.flapping *= 0.9;
            k.flap += k.flapping * 2.0;

            k.bee_roll_old = k.bee_roll;
            k.bee_roll = if input.shared.bee_rolling {
                (k.bee_roll + 0.2).min(1.0)
            } else {
                (k.bee_roll - 0.24).max(0.0)
            };

            let axolotl_moving = self.core.walk.current_speed() > 1.0e-5
                || self.core.x_rot != self.core.x_rot_old
                || self.core.body_rot != self.core.body_rot_old;
            let in_water_state = !input.playing_dead && input.is_in_water;
            let on_ground_state = !input.playing_dead && !input.is_in_water && input.on_ground;
            k.axolotl_old = k.axolotl;
            for (slot, active) in k.axolotl.iter_mut().zip([
                input.playing_dead,
                in_water_state,
                on_ground_state,
                axolotl_moving,
            ]) {
                *slot = binary_animator_tick(*slot, active);
            }

            if input.shared.panda_rolling {
                k.roll_counter += 1;
                if k.roll_counter > 32 {
                    k.roll_counter = 0;
                }
            } else {
                k.roll_counter = 0;
            }

            tick_animation_states(
                self.kind,
                k,
                &mut self.rng,
                input,
                self.ticks.wrapping_add(1) as i32,
                self.core.walk.current_speed() > 1.0e-5,
                axolotl_moving,
            );

            if k.jump_ticks != k.jump_duration {
                k.jump_ticks += 1;
            } else if k.jump_duration != 0 {
                k.jump_ticks = 0;
                k.jump_duration = 0;
            }

            if k.lowering_head {
                k.lower_head_ticks += 1;
            } else {
                k.lower_head_ticks -= 2;
            }
            k.lower_head_ticks = k.lower_head_ticks.clamp(0, GOAT_LOWER_HEAD_TICKS);

            k.holding_ticks_old = k.holding_ticks;
            let holding_step = if input.shared.main_hand.is_empty() {
                -1.0
            } else {
                1.0
            };
            k.holding_ticks = (k.holding_ticks + holding_step).clamp(0.0, 5.0);
            if input.shared.dancing {
                k.dancing_ticks += 1.0;
                k.spinning_ticks_old = k.spinning_ticks;
                k.spinning = k.dancing_ticks % 55.0 < 15.0;
                let spin_step = if k.spinning { 1.0 } else { -1.0 };
                k.spinning_ticks = (k.spinning_ticks + spin_step).clamp(0.0, 15.0);
            } else {
                k.dancing_ticks = 0.0;
                k.spinning_ticks = 0.0;
                k.spinning_ticks_old = 0.0;
                k.spinning = false;
            }

            dash_synced(k, input, self.ticks == 0);
            k.dash_cooldown = (k.dash_cooldown - 1).max(0);
            in_ground_synced(k, input, self.ticks == 0);
            k.shake_time = (k.shake_time - 1).max(0);

            if k.fangs_started {
                k.fangs_life -= 1;
            }

            k.head_y_rots_old = k.head_y_rots;
            k.head_x_rots_old = k.head_x_rots;
            for i in 0..2 {
                match input.head_targets[i] {
                    Some(target) => {
                        let head_angle = (self.core.body_rot + 180.0 * i as f32).to_radians();
                        let hx = self.core.pos[0] + (head_angle.cos() * 1.3 * input.scale) as f64;
                        let hy = self.core.pos[1] + (2.2 * input.scale) as f64;
                        let hz = self.core.pos[2] + (head_angle.sin() * 1.3 * input.scale) as f64;
                        let dx = (target[0] - hx) as f32;
                        let dy = (target[1] - hy) as f32;
                        let dz = (target[2] - hz) as f32;
                        let flat = (dx * dx + dz * dz).sqrt();
                        let y_target = dz.atan2(dx).to_degrees() - 90.0;
                        let x_target = -dy.atan2(flat).to_degrees();
                        k.head_x_rots[i] = rot_lerp_capped(k.head_x_rots[i], x_target, 40.0);
                        k.head_y_rots[i] = rot_lerp_capped(k.head_y_rots[i], y_target, 10.0);
                    }
                    None => {
                        k.head_y_rots[i] =
                            rot_lerp_capped(k.head_y_rots[i], self.core.body_rot, 10.0);
                    }
                }
            }
        }

        if input.is_passenger || input.dead {
            self.core.walk.stop();
        } else {
            let position_scale = if input.shared.is_baby { 3.0 } else { 1.0 };
            let frog_jumping = matches!(self.kind, EntityKind::Frog)
                && self.k().anim[anim_slot::frog::JUMP].is_started();
            let target = if input.walk_halted || frog_jumping {
                0.0
            } else {
                walk_target(self.kind, self.core.pos_old, self.core.pos)
            };
            self.core
                .walk
                .update(target, input.walk_factor, position_scale);
        }

        self.ticks = self.ticks.wrapping_add(1);
        self.core.tick_counters(input.dead);

        if self.is_living {
            self.tick_head_turn(input);
        }

        self.sampled = Sampled::from_input(input);
    }

    fn tick_head_turn(&mut self, input: &TickInput) {
        use EntityKind as K;
        let core = &mut self.core;
        let max_head = max_head_y_rot(self.kind);
        core.carries_mob &= input.shared.ridden;
        match self.kind {
            K::Player | K::Mannequin => return core.turn_body(),
            K::ArmorStand => {
                core.body_rot_old = core.y_rot_old;
                core.body_rot = core.y_rot;
            }
            K::Shulker => {
                if !input.is_passenger {
                    core.body_rot = 0.0;
                }
            }
            K::EnderDragon => core.body_rot = core.y_rot,
            K::Squid | K::GlowSquid if input.is_in_water => core.body_rot = core.y_rot,
            K::Phantom => {
                core.head_rot = core.body_rot;
                core.body_rot = core.y_rot;
            }
            K::Creaking if !input.shared.can_move => {}
            K::Camel | K::CamelHusk if input.camel_pose.0 || input.camel_pose.1 < 52 => {
                core.clamp_head_to_body(max_head);
            }
            K::Armadillo if input.shared.armadillo_state != 0 => core.clamp_head_to_body(0.0),
            _ => {
                match self.kind {
                    K::HappyGhast if input.shared.ridden => {
                        core.head_rot = core.y_rot;
                        core.body_rot = core.y_rot;
                    }
                    K::Endermite | K::Silverfish => core.body_rot = core.y_rot_old,
                    _ => {}
                }
                core.turn_mob(max_head);
            }
        }
        core.range_checks();
    }

    fn k(&self) -> &KindAnim {
        self.kind_state.as_deref().unwrap_or(&EMPTY_KIND_ANIM)
    }

    fn with_kind(&mut self, f: impl FnOnce(&mut KindAnim)) {
        if let Some(k) = self.kind_state.as_deref_mut() {
            f(k);
        }
    }

    pub fn set_acceleration_power(&mut self, power: f64) {
        self.body.acceleration_power = power;
    }

    pub fn swing_hand(&mut self, off_hand: bool, animation: SwingAnimation) {
        self.core
            .swing(off_hand != self.sampled.shared.left_handed, animation);
    }

    pub fn follow_held_swing(&mut self, held: [SwingAnimation; 2]) {
        self.core
            .follow_held_swing(held, self.sampled.shared.left_handed);
    }

    pub fn hurt(&mut self) {
        self.core.hurt();
    }

    pub fn damage(&mut self) {
        self.core.damage();
    }

    pub fn eat_grass(&mut self) {
        self.with_kind(|k| k.eat_ticks = EAT_ANIMATION_TICKS);
    }

    pub fn prime_tnt_minecart(&mut self) {
        if self.kind == EntityKind::TntMinecart {
            self.with_kind(|k| k.minecart_fuse = MINECART_TNT_FUSE);
        }
    }

    pub fn shake_wetness(&mut self) {
        self.with_kind(|k| {
            k.wet = true;
            k.shaking = true;
            k.shake_anim = 0.0;
            k.shake_anim_old = 0.0;
        });
    }

    pub fn cancel_shake(&mut self) {
        self.with_kind(|k| {
            k.shaking = false;
            k.shake_anim = 0.0;
            k.shake_anim_old = 0.0;
        });
    }

    pub fn attack_animation(&mut self) {
        let kind = self.kind;
        let tick = self.ticks as i32;
        self.with_kind(|k| match kind {
            EntityKind::EvokerFangs => k.fangs_started = true,
            EntityKind::Warden => {
                k.anim[anim_slot::warden::ROAR].stop();
                k.anim[anim_slot::warden::ATTACK].start(tick);
            }
            EntityKind::Creaking => k.attack_ticks = CREAKING_ATTACK_TICKS,
            _ => k.attack_ticks = 10,
        });
    }

    pub fn sonic_charge(&mut self) {
        if !matches!(self.kind, EntityKind::Warden) {
            return;
        }
        let tick = self.ticks as i32;
        self.with_kind(|k| k.anim[anim_slot::warden::SONIC_BOOM].start(tick));
    }

    pub fn armadillo_peek(&mut self) {
        if matches!(self.kind, EntityKind::Armadillo) {
            self.with_kind(|k| k.peek_received = true);
        }
    }

    pub fn creaking_shake(&mut self) {
        if matches!(self.kind, EntityKind::Creaking) {
            self.with_kind(|k| k.invulnerable_ticks = CREAKING_INVULNERABLE_TICKS);
        }
    }

    fn synced_data_updated(&mut self, input: &TickInput) {
        let tick = self.ticks as i32;
        let kind = self.kind;
        let pose_changed = input.pose != self.sampled.pose;
        let sniffer_changed = input.shared.sniffer_state != self.sampled.shared.sniffer_state;
        let armadillo_changed = input.shared.armadillo_state != self.sampled.shared.armadillo_state;
        let leash_changed = input.leash_holder != self.sampled.leash_holder;
        let attack_target_changed = input.shared.attack_target != self.sampled.shared.attack_target;
        let Some(k) = self.kind_state.as_deref_mut() else {
            return;
        };
        match kind {
            EntityKind::Warden if pose_changed => {
                use crate::entities::state::anim_slot::warden as s;
                match input.pose {
                    Pose::Emerging => k.anim[s::EMERGE].start(tick),
                    Pose::Digging => k.anim[s::DIGGING].start(tick),
                    Pose::Roaring => k.anim[s::ROAR].start(tick),
                    Pose::Sniffing => k.anim[s::SNIFF].start(tick),
                    _ => {}
                }
            }
            EntityKind::Breeze if pose_changed => {
                use crate::entities::state::anim_slot::breeze as s;
                for slot in [s::SHOOT, s::IDLE, s::INHALE, s::LONG_JUMP] {
                    k.anim[slot].stop();
                }
                match input.pose {
                    Pose::Shooting => k.anim[s::SHOOT].start_if_stopped(tick),
                    Pose::Inhaling => k.anim[s::INHALE].start_if_stopped(tick),
                    Pose::Sliding => k.anim[s::SLIDE].start_if_stopped(tick),
                    _ => {}
                }
            }
            EntityKind::Frog if pose_changed => {
                use crate::entities::state::anim_slot::frog as s;
                for (slot, pose) in [
                    (s::JUMP, Pose::LongJumping),
                    (s::CROAK, Pose::Croaking),
                    (s::TONGUE, Pose::UsingTongue),
                ] {
                    if input.pose == pose {
                        k.anim[slot].start(tick);
                    } else {
                        k.anim[slot].stop();
                    }
                }
            }
            EntityKind::Sniffer if sniffer_changed => {
                use crate::entities::state::anim_slot::sniffer as s;
                for slot in [
                    s::DIGGING,
                    s::SNIFFING,
                    s::RISING,
                    s::FEELING_HAPPY,
                    s::SCENTING,
                ] {
                    k.anim[slot].stop();
                }
                let start = match input.shared.sniffer_state {
                    1 => Some(s::FEELING_HAPPY),
                    2 => Some(s::SCENTING),
                    3 => Some(s::SNIFFING),
                    5 => Some(s::DIGGING),
                    6 => Some(s::RISING),
                    _ => None,
                };
                if let Some(slot) = start {
                    k.anim[slot].start_if_stopped(tick);
                }
            }
            EntityKind::Armadillo if armadillo_changed => k.in_state_ticks = 0,
            EntityKind::Rabbit if leash_changed => {
                k.anim[anim_slot::rabbit::IDLE_HEAD_TILT].stop();
            }
            EntityKind::Guardian | EntityKind::ElderGuardian if attack_target_changed => {
                k.guardian_attack_time = 0;
            }
            _ => {}
        }
    }

    pub fn squid_anim_sync(&mut self) {
        self.with_kind(|k| k.tentacle_movement = 0.0);
    }

    pub fn jump(&mut self) {
        self.with_kind(|k| {
            k.jump_duration = RABBIT_JUMP_DURATION;
            k.jump_ticks = 0;
        });
    }

    pub fn lower_head(&mut self, lowering: bool) {
        self.with_kind(|k| k.lowering_head = lowering);
    }

    pub fn stunned(&mut self) {
        self.with_kind(|k| k.stunned_ticks = 40);
    }

    pub fn offer_flower(&mut self, offering: bool) {
        self.with_kind(|k| k.offer_flower_ticks = if offering { 400 } else { 0 });
    }

    pub fn tendril_shiver(&mut self) {
        self.with_kind(|k| k.tendril_ticks = 10);
    }

    pub fn wiggle(&mut self) {
        self.with_kind(|k| k.wiggle_ticks = 0);
    }

    pub fn position(&self, partial: f32) -> [f64; 3] {
        self.core.position(self.own_partial(partial))
    }

    pub fn velocity(&self) -> [f64; 3] {
        self.body.velocity
    }

    fn rocket_rotation(&mut self) {
        fn lerp_rotation(mut old: f32, new: f32) -> f32 {
            while new - old < -180.0 {
                old -= 360.0;
            }
            while new - old >= 180.0 {
                old += 360.0;
            }
            lerp(0.2, old, new)
        }
        let [x, y, z] = self.body.velocity;
        let horizontal = x.hypot(z);
        self.core.x_rot = lerp_rotation(
            self.core.x_rot_old,
            (y.atan2(horizontal) * 57.295_776_367_187_5) as f32,
        );
        self.core.y_rot = lerp_rotation(
            self.core.y_rot_old,
            (x.atan2(z) * 57.295_776_367_187_5) as f32,
        );
    }

    pub fn look(&self, partial: f32) -> (f32, f32) {
        let partial = self.own_partial(partial);
        (
            rot_lerp(partial, self.core.y_rot_old, self.core.y_rot),
            lerp(partial, self.core.x_rot_old, self.core.x_rot),
        )
    }

    pub fn bounding_box_height(&self) -> f32 {
        self.sampled.bounding_box_height
    }

    pub fn bounding_box_width(&self) -> f32 {
        self.sampled.bounding_box_width
    }

    pub fn eye_height(&self) -> f32 {
        self.sampled.eye_height
    }

    pub fn is_invisible(&self) -> bool {
        self.sampled.is_invisible
    }

    pub fn display_fire(&self) -> bool {
        self.sampled.display_fire
    }

    pub fn leash_holder(&self) -> Option<i32> {
        self.sampled.leash_holder
    }

    pub fn outline(&self) -> u32 {
        self.sampled.outline
    }

    pub fn scale(&self) -> f32 {
        self.sampled.scale
    }

    pub fn age_scale(&self) -> f32 {
        if !self.sampled.shared.is_baby {
            return 1.0;
        }
        match self.kind {
            EntityKind::Turtle => 0.3,
            EntityKind::HappyGhast => 0.2375,
            EntityKind::Goat => 0.55,
            EntityKind::Camel | EntityKind::CamelHusk | EntityKind::Armadillo => 0.6,
            EntityKind::Dolphin => 0.65,
            _ => 0.5,
        }
    }

    pub fn seat_body(&self) -> SeatBody {
        SeatBody {
            pos: self.core.pos,
            y_rot: self.core.y_rot,
            scale: (self.sampled.scale * self.age_scale()) as f64,
            width: self.sampled.bounding_box_width as f64,
            height: self.sampled.bounding_box_height as f64,
            stand: self.kind_state.as_deref().map_or(0.0, |k| k.jump_old),
        }
    }

    pub fn set_seated_pos(&mut self, pos: [f64; 3]) {
        self.core.seat(pos);
    }

    pub fn out_of_control_ticks(&self) -> f32 {
        self.k().out_of_control_ticks
    }

    pub fn turn_in_boat(&mut self, boat_y_rot: f32, animal_offset: Option<f32>) {
        if crate::play::entity_collect::is_mob(self.kind) {
            let body = boat_y_rot + animal_offset.unwrap_or(0.0);
            self.core.body_rot = body;
            self.core.y_rot = body;
            self.core.clamp_head_to_body(max_head_y_rot(self.kind));
        } else {
            boat_rider_turn(&mut self.core, self.is_living, boat_y_rot, animal_offset);
        }
    }

    pub fn set_carries_mob(&mut self, carries: bool) {
        self.core.carries_mob = carries;
    }
}

pub fn boat_rider_turn(
    core: &mut LivingCore,
    living: bool,
    boat_y_rot: f32,
    animal_offset: Option<f32>,
) {
    let delta = wrap_degrees(core.y_rot - boat_y_rot);
    let step = delta.clamp(-105.0, 105.0) - delta;
    core.y_rot_old += step;
    core.y_rot += step;
    if !living {
        core.body_rot_old += step;
        core.head_rot_old += step;
        core.body_rot = core.y_rot;
        core.head_rot = core.y_rot;
        return;
    }
    core.body_rot = boat_y_rot;
    core.head_rot = core.y_rot;
    if let Some(offset) = animal_offset {
        core.body_rot += offset;
        core.head_rot += offset;
    }
}

impl EntityAnim {
    pub fn shared(&self) -> &crate::entities::state::ExtrasShared {
        &self.sampled.shared
    }

    fn render_offset(&self, partial: f32, frame: f32) -> [f32; 3] {
        if self.kind == EntityKind::Enderman && self.sampled.shared.creepy {
            return self.creepy_jitter(frame);
        }
        let k = self.k();
        let Some(old) = k.attach_pos.filter(|_| k.teleport_interp > 0) else {
            return [0.0; 3];
        };
        let mut scale = (k.teleport_interp as f32 - partial) / SHULKER_TELEPORT_TICKS as f32;
        scale *= scale;
        let current = block_pos(self.core.pos);
        [
            -((current[0] - old[0]) as f32 * scale),
            -((current[1] - old[1]) as f32 * scale),
            -((current[2] - old[2]) as f32 * scale),
        ]
    }

    fn creepy_jitter(&self, partial: f32) -> [f32; 3] {
        let seed =
            (i64::from(self.id) << 32) ^ ((self.ticks as i64) << 24) ^ i64::from(partial.to_bits());
        let mut rng = JavaRandom::new(seed);
        let d = 0.02 * f64::from(self.sampled.scale);
        let x = rng.next_gaussian() * d;
        let z = rng.next_gaussian() * d;
        [x as f32, 0.0, z as f32]
    }

    pub fn sample(&self, frame: f32) -> EntityState {
        let partial = self.own_partial(frame);
        let head_rot = rot_lerp(partial, self.core.head_rot_old, self.core.head_rot);
        let body_rot = self.solve_body_rot(head_rot, partial);
        let x_rot = lerp(partial, self.core.x_rot_old, self.core.x_rot);
        let mut extras = Extras::with_shared(self.sampled.shared.clone());
        extras.eating = self.sampled.eating;
        extras.display_state = self
            .display_state(frame)
            .map(|(state, progress)| (state.clone(), progress));
        extras.ticks_since_kinetic_hit = self
            .kinetic_hit_at
            .map_or(0.0, |at| self.ticks.wrapping_sub(at) as f32 + partial);
        extras.vehicle_hurt = self.k().vehicle_hurt as f32 - partial;
        extras.vehicle_damage = (self.k().vehicle_damage - partial).max(0.0);
        extras.rail = self
            .rails
            .as_deref()
            .and_then(|r| r.pose(self.core.position(partial)));
        extras.parrot_pose = if self.sampled.shared.sitting {
            2
        } else if self.sampled.on_ground {
            1
        } else {
            0
        };
        extras.on_ground = self.sampled.on_ground && self.speed_sqr < 1.0e-7;
        extras.attack_target_body = self.sampled.attack_target;
        if self.kind == EntityKind::Tnt {
            extras.fuse_remaining = self.sampled.shared.fuse as f32 - partial + 1.0;
        }

        if let Some(k) = self.kind_state.as_deref() {
            extras.swell = lerp(partial, k.swell_old, k.swell);
            extras.peek = lerp(partial, k.peek_old, k.peek);
            extras.jump_progress = lerp(partial, k.jump_old, k.jump);
            extras.paddle_left = if self.sampled.paddling_left {
                lerp(partial, k.paddle_old[0], k.paddle[0])
            } else {
                0.0
            };
            extras.paddle_right = if self.sampled.paddling_right {
                lerp(partial, k.paddle_old[1], k.paddle[1])
            } else {
                0.0
            };
            extras.bubble_angle = lerp(partial, k.bubble_angle_old, k.bubble_angle);
            extras.eating |= k.eat_ticks > 0;
            extras.render_offset = self.render_offset(partial, frame);

            let eat = k.eat_ticks as f32;
            extras.head_eat_position_scale = if k.eat_ticks <= 0 {
                0.0
            } else if (4..=36).contains(&k.eat_ticks) {
                1.0
            } else if k.eat_ticks < 4 {
                (eat - partial) / 4.0
            } else {
                -((eat - 40.0) - partial) / 4.0
            };
            extras.head_eat_angle_scale = if k.eat_ticks > 4 && k.eat_ticks <= 36 {
                let scale = (eat - 4.0 - partial) / 32.0;
                0.628_318_55 + 0.219_911_49 * (scale * 28.7).sin()
            } else if k.eat_ticks > 0 {
                0.628_318_55
            } else {
                x_rot.to_radians()
            };

            extras.shake_anim = lerp(partial, k.shake_anim_old, k.shake_anim);
            extras.wet_shade = if k.wet {
                (0.75 + extras.shake_anim / 2.0 * 0.25).min(1.0)
            } else {
                1.0
            };
            extras.head_roll_angle =
                lerp(partial, k.interest_old, k.interest) * 0.15 * std::f32::consts::PI;

            extras.attack_ticks = if k.attack_ticks > 0 {
                k.attack_ticks as f32 - partial
            } else {
                0.0
            };
            extras.attack_animation_remaining_ticks = k.attack_ticks;
            extras.stunned_ticks = if k.stunned_ticks > 0 {
                k.stunned_ticks as f32 - partial
            } else {
                0.0
            };
            extras.roar_animation = if k.roar_ticks > 0 {
                ((20 - k.roar_ticks) as f32 + partial) / 20.0
            } else {
                0.0
            };
            extras.offer_flower_ticks = k.offer_flower_ticks;

            extras.tendril_animation =
                lerp(partial, k.tendril_ticks_old as f32, k.tendril_ticks as f32) / 10.0;
            extras.heart_animation =
                lerp(partial, k.heart_ticks_old as f32, k.heart_ticks as f32) / 10.0;

            extras.wiggle = k.wiggle_ticks as f32 + partial;

            extras.swim_amount = k.swim.get(partial);
            if extras.fall_flying {
                let ticks = k.fall_fly_ticks as f32 + partial;
                extras.fall_flying_scale = (ticks * ticks / 100.0).min(1.0);
                if self.kind == EntityKind::Mannequin {
                    let c = &self.core;
                    extras.flying_y_rot = crate::entities::living::flying_y_rot(
                        rot_lerp(partial, c.head_rot_old, c.head_rot),
                        lerp(partial, c.x_rot_old, c.x_rot),
                        self.body.velocity,
                    )
                    .unwrap_or(0.0);
                }
            }
            if let Some(cloak) = k.cloak.as_deref() {
                extras.cape = cloak.cape(&self.core, body_rot, extras.fall_flying_scale, partial);
            }
            extras.elytra = std::array::from_fn(|i| lerp(partial, k.elytra_old[i], k.elytra[i]));
            extras.ticks_using_item = if extras.using_item {
                k.use_ticks as f32 + partial
            } else {
                0.0
            };
            extras.crouch_amount = lerp(partial, k.crouch_old, k.crouch);
            extras.stand_scale = lerp(partial, k.bear_stand_old, k.bear_stand) / 6.0;
            extras.sit_amount = lerp(partial, k.panda_old[0], k.panda[0]);
            extras.lie_on_back_amount = lerp(partial, k.panda_old[1], k.panda[1]);
            extras.roll_amount = if extras.is_baby {
                0.0
            } else {
                lerp(partial, k.panda_old[2], k.panda[2])
            };
            extras.lie_down_amount = lerp(partial, k.cat_old[0], k.cat[0]);
            extras.lie_down_amount_tail = lerp(partial, k.cat_old[1], k.cat[1]);
            extras.relax_state_one_amount = lerp(partial, k.cat_old[2], k.cat[2]);
            extras.eat_animation = lerp(partial, k.horse_eat_old, k.horse_eat);
            extras.stand_animation = extras.jump_progress;
            extras.feeding_animation = lerp(partial, k.mouth_anim_old, k.mouth_anim);
            extras.animate_tail = k.tail_counter > 0;

            extras.tentacle_angle = lerp(partial, k.tentacle_angle_old, k.tentacle_angle);
            extras.squid_x_body_rot = lerp(partial, k.squid_x_rot_old, k.squid_x_rot);
            extras.squid_z_body_rot = lerp(partial, k.squid_z_rot_old, k.squid_z_rot);

            extras.squish = lerp(partial, k.squish_old, k.squish);
            extras.fuse_remaining = if k.cube_fuse >= 0 {
                k.cube_fuse as f32 - partial + 1.0
            } else {
                0.0
            };

            extras.spikes_animation = lerp(partial, k.spikes_anim_old, k.spikes_anim);
            extras.tail_animation = lerp(partial, k.tail_anim_old, k.tail_anim);
            extras.guardian_attack_time = k.guardian_attack_time as f32 + partial;
            extras.minecart_fuse = if k.minecart_fuse > -1 {
                k.minecart_fuse as f32 - partial + 1.0
            } else {
                -1.0
            };

            extras.flap_time = if matches!(self.kind, EntityKind::Phantom) {
                (self.id * PHANTOM_FLAP_OFFSET) as f32 + self.ticks as f32 + partial
            } else {
                lerp(partial, k.flap_time_old, k.flap_time)
            };

            if let Some(d) = k.dragon.as_deref() {
                use super::state::{DragonHeadMode, DragonPose};
                let history_partial = if d.dying { 0.0 } else { partial };
                let phase = self.sampled.shared.dragon_phase;
                let head_mode = if dragon_phase_is_landing_or_taking_off(phase) {
                    let egg = [0.5, f64::from(d.egg_y.unwrap_or(0)) + 0.5, 0.5];
                    let distance_to_egg: f64 =
                        (0..3).map(|a| (egg[a] - self.core.pos[a]).powi(2)).sum();
                    DragonHeadMode::LandingOrTakingOff { distance_to_egg }
                } else if dragon_phase_is_sitting(phase) {
                    DragonHeadMode::Sitting
                } else {
                    DragonHeadMode::Flying
                };
                extras.dragon = Some(Box::new(DragonPose {
                    history: std::array::from_fn(|delay| d.get_lerp(delay, history_partial)),
                    head_mode,
                    nearest_crystal: d.nearest_crystal,
                }));
            }

            extras.flap = lerp(partial, k.flap_old, k.flap);
            extras.flap_speed = lerp(partial, k.flap_speed_old, k.flap_speed);
            extras.flap_angle = (extras.flap.sin() + 1.0) * extras.flap_speed;
            extras.bee_roll = lerp(partial, k.bee_roll_old, k.bee_roll);

            extras.playing_dead_factor =
                binary_animator_factor(k.axolotl_old[0], k.axolotl[0], partial);
            extras.in_water_factor =
                binary_animator_factor(k.axolotl_old[1], k.axolotl[1], partial);
            extras.on_ground_factor =
                binary_animator_factor(k.axolotl_old[2], k.axolotl[2], partial);
            extras.moving_factor = binary_animator_factor(k.axolotl_old[3], k.axolotl[3], partial);

            extras.roll_time = if k.roll_counter > 0 {
                k.roll_counter as f32 + partial
            } else {
                0.0
            };

            extras.jump_completion = if k.jump_duration == 0 {
                0.0
            } else {
                (k.jump_ticks as f32 + partial) / k.jump_duration as f32
            };

            let max_ramming = if extras.is_baby { 52.5 } else { 30.0 };
            extras.ramming_x_head_rot = (k.lower_head_ticks as f32 / GOAT_LOWER_HEAD_TICKS as f32
                * max_ramming)
                .to_radians();

            extras.holding_progress = lerp(partial, k.holding_ticks_old, k.holding_ticks) / 5.0;
            extras.spinning_progress = lerp(partial, k.spinning_ticks_old, k.spinning_ticks) / 15.0;
            extras.spinning = k.spinning;

            extras.jump_cooldown = (k.dash_cooldown as f32 - partial).max(0.0);

            extras.anim = k.anim;
            extras.eyes_glowing = if extras.tearing_down {
                k.eyes_glowing
            } else {
                extras.active
            };
            extras.hiding_in_shell = match extras.armadillo_state {
                1 => k.in_state_ticks > ARMADILLO_ROLLING_HIDE_AFTER,
                2 => true,
                3 => k.in_state_ticks < ARMADILLO_UNROLLING_HIDE_UNTIL,
                _ => false,
            };

            extras.arrow_shake = k.shake_time as f32 - partial;

            extras.bite_progress = if !k.fangs_started {
                0.0
            } else {
                let remaining = k.fangs_life - 2;
                if remaining <= 0 {
                    1.0
                } else {
                    1.0 - (remaining as f32 - partial) / 20.0
                }
            };

            for i in 0..2 {
                extras.head_y_rots[i] = rot_lerp(partial, k.head_y_rots_old[i], k.head_y_rots[i]);
                extras.head_x_rots[i] = rot_lerp(partial, k.head_x_rots_old[i], k.head_x_rots[i]);
            }
        }

        if self.new_cart {
            let pose = match self
                .cart_lerp
                .as_deref()
                .and_then(|view| view.sample(partial))
            {
                Some(step) => {
                    let at = self.core.position(partial);
                    for i in 0..3 {
                        extras.render_offset[i] += (step.pos[i] - at[i]) as f32;
                    }
                    NewCartPose {
                        y_rot: step.y_rot,
                        x_rot: step.x_rot,
                    }
                }
                None => NewCartPose {
                    y_rot: self.core.y_rot,
                    x_rot: self.core.x_rot,
                },
            };
            extras.cart_new = Some(pose);
        }
        if self.kind != EntityKind::Shulker
            && let Some(offset) = self
                .cart_ride
                .as_deref()
                .and_then(|ride| ride.passenger_offset(partial))
        {
            for i in 0..3 {
                extras.render_offset[i] += offset[i] as f32;
            }
        }

        let (death_time, has_red_overlay) = match self.k().dragon.as_deref() {
            Some(d) if d.death_time > 0 => (d.death_time as f32 + partial, false),
            Some(_) => (0.0, self.core.hurt_time(0.0) > 0.0),
            None if self.sampled.shared.tearing_down => (0.0, false),
            None => (self.core.death_time(partial), self.core.has_red_overlay()),
        };

        let is_upside_down = matches!(extras.name.as_deref(), Some("Dinnerbone") | Some("Grumm"))
            && extras
                .avatar
                .as_deref()
                .is_none_or(|a| a.shows(Avatar::CAPE_BIT));
        let look_sign = if is_upside_down { -1.0 } else { 1.0 };

        EntityState {
            id: self.id,
            kind: self.kind,
            pos: self.core.position(partial),
            body_rot,
            y_rot: wrap_degrees(head_rot - body_rot) * look_sign,
            x_rot: x_rot * look_sign,
            age_ticks: self.ticks as f32 + partial,
            walk_pos: self.core.walk.position(partial),
            walk_speed: self.core.walk.speed(partial),
            death_time,
            scale: self.sampled.scale,
            age_scale: if self.sampled.shared.is_baby {
                0.5
            } else {
                1.0
            },
            bounding_box_width: self.sampled.bounding_box_width,
            bounding_box_height: self.sampled.bounding_box_height,
            eye_height: self.sampled.eye_height,
            is_invisible: self.sampled.is_invisible,
            is_in_water: self.sampled.is_in_water,
            is_shaking: self.sampled.is_shaking,
            is_upside_down,
            is_auto_spin_attack: self.sampled.is_auto_spin_attack,
            has_red_overlay,
            display_fire: self.sampled.display_fire,
            pose: self.sampled.pose,
            bed_orientation: self.sampled.bed_orientation,
            attack_time: self.core.swing_animation(partial),
            swing_left: self.core.current_swing().is_some_and(|s| s.left_arm),
            swing_kind: self.core.current_swing().map(|s| s.animation.kind),
            extras,
            carrier: None,
            frozen_light: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mob_walks_a_third_of_a_packet_per_tick() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        input.pos = [3.0, 0.0, 0.0];
        anim.tick(input.clone());
        assert!((anim.position(1.0)[0] - 1.0).abs() < 1e-5);
        anim.tick(input.clone());
        assert!((anim.position(1.0)[0] - 2.0).abs() < 1e-5);
        anim.tick(input);
        assert!((anim.position(1.0)[0] - 3.0).abs() < 1e-5);
    }

    #[test]
    fn a_display_made_mid_run_stays_with_its_walk() {
        use crate::util::interp::Target;
        use azalea_protocol::packets::game::c_entity_position_sync::PositionPath;
        for steps_before in [0, 1, 2] {
            let mut handler = Interpolation::linear(4);
            let (mut pos, mut y_rot, mut x_rot) = ([0.0; 3], 0.0, 0.0);
            let path = PositionPath::Linear(azalea_core::position::Vec3::new(4.0, 0.0, 0.0));
            let target = Target {
                pos: &mut pos,
                y_rot: &mut y_rot,
                x_rot: &mut x_rot,
            };
            handler.interpolate_to(target, Some(&path), Some((40.0, 0.0)));
            let mut old = (pos, y_rot, x_rot);
            let step = |pos: &mut [f64; 3],
                        y_rot: &mut f32,
                        x_rot: &mut f32,
                        handler: &mut Interpolation| {
                handler.interpolate_with(Target { pos, y_rot, x_rot }, 1.0, |_| true);
            };
            for _ in 0..steps_before {
                old = (pos, y_rot, x_rot);
                step(&mut pos, &mut y_rot, &mut x_rot, &mut handler);
            }

            let mut anim = EntityAnim::new(1, EntityKind::ItemDisplay);
            anim.start_display(&handler, (pos, y_rot, x_rot), old);
            let mut input = TickInput::new();
            input.is_living = false;
            input.pos = [4.0, 0.0, 0.0];
            input.y_rot = 40.0;
            for _ in 0..5 {
                anim.tick(input.clone());
                assert!((anim.position(0.0)[0] - old.0[0]).abs() < 1e-5);
                assert!((anim.position(1.0)[0] - pos[0]).abs() < 1e-5);
                assert!((anim.look(0.0).0 - old.1).abs() < 1e-3);
                assert!((anim.look(1.0).0 - y_rot).abs() < 1e-3);
                old = (pos, y_rot, x_rot);
                step(&mut pos, &mut y_rot, &mut x_rot, &mut handler);
            }
        }
    }

    #[test]
    fn a_frozen_mob_waits_with_its_target() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        input.pos = [3.0, 0.0, 0.0];
        anim.tick(input.clone());
        anim.set_frozen(true);
        for _ in 0..3 {
            anim.tick_frozen(&input, &crate::entities::physics::Void);
            assert!((anim.position(0.25)[0] - 1.0).abs() < 1e-5);
        }
        anim.set_frozen(false);
        anim.tick(input);
        assert!((anim.position(0.0)[0] - 1.0).abs() < 1e-5);
        assert!((anim.position(1.0)[0] - 2.0).abs() < 1e-5);
    }

    #[test]
    fn a_packet_correction_is_a_snap_and_not_a_lerp() {
        let mut anim = EntityAnim::new(1, EntityKind::ItemFrame);
        let mut input = TickInput::new();
        input.is_living = false;
        anim.tick(input.clone());
        input.pos = [3.0, 0.0, 0.0];
        anim.tick(input);
        assert!(
            (anim.position(0.0)[0] - 3.0).abs() < 1e-5,
            "{}",
            anim.position(0.0)[0]
        );
        assert!(
            (anim.position(1.0)[0] - 3.0).abs() < 1e-5,
            "{}",
            anim.position(1.0)[0]
        );
    }

    #[test]
    fn an_arrow_flies_on_the_velocity_it_was_given() {
        let mut anim = EntityAnim::new(1, EntityKind::Arrow);
        let mut input = TickInput::new();
        input.is_living = false;
        input.velocity = Some(([1.0, 0.0, 0.0], 1));
        anim.tick(input.clone());
        assert!(
            (anim.position(1.0)[0] - 0.99).abs() < 1e-9,
            "{}",
            anim.position(1.0)[0]
        );
        assert!(
            (anim.position(0.5)[0] - 0.495).abs() < 1e-9,
            "{}",
            anim.position(0.5)[0]
        );
        anim.tick(input);
        assert!(anim.position(1.0)[1] < 0.0, "{}", anim.position(1.0)[1]);
    }

    #[test]
    fn a_jump_past_sixty_four_blocks_snaps() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        input.pos = [100.0, 0.0, 0.0];
        anim.tick(input);
        assert_eq!(anim.position(0.0)[0], 100.0);
        assert_eq!(anim.position(1.0)[0], 100.0);
    }

    #[test]
    fn a_head_yaw_packet_takes_three_ticks() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        let mut input = TickInput::new();
        input.head_rot = Some(0.0);
        anim.tick(input.clone());
        input.head_rot = Some(90.0);
        anim.tick(input.clone());
        let head = |anim: &EntityAnim| anim.sample(1.0).y_rot + anim.sample(1.0).body_rot;
        assert!((head(&anim) - 30.0).abs() < 1e-3, "{}", head(&anim));
        anim.tick(input.clone());
        assert!((head(&anim) - 60.0).abs() < 1e-3, "{}", head(&anim));
        anim.tick(input);
        assert!((head(&anim) - 90.0).abs() < 1e-3, "{}", head(&anim));
    }

    #[test]
    fn a_standing_mob_turns_its_body_after_its_head_holds_still() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        input.head_rot = Some(90.0);
        let mut body_after = |ticks: usize| {
            for _ in 0..ticks {
                anim.tick(input.clone());
            }
            anim.body_rot_pair().1
        };
        let waiting = body_after(3 + 10);
        assert!((waiting - 15.0).abs() < 1e-3, "{waiting}");
        let half = body_after(5);
        assert!((half - 52.5).abs() < 1e-3, "{half}");
        let square = body_after(5);
        assert!((square - 90.0).abs() < 1e-3, "{square}");
    }

    #[test]
    fn a_moving_mob_squares_its_body_with_its_yaw() {
        let mut core = LivingCore::default();
        core.pos[0] = 0.1;
        core.y_rot = -90.0;
        core.turn_mob(75.0);
        assert_eq!(core.body_rot, -90.0);
        assert!((core.head_rot + 15.0).abs() < 1e-3, "{}", core.head_rot);
    }

    #[test]
    fn a_shulker_never_turns_its_body() {
        let mut anim = EntityAnim::new(1, EntityKind::Shulker);
        let mut input = TickInput::new();
        input.head_rot = Some(90.0);
        for _ in 0..30 {
            anim.tick(input.clone());
        }
        assert_eq!(anim.body_rot_pair(), (0.0, 0.0));
    }

    #[test]
    fn a_shulker_snaps_to_the_block_centre_and_slides() {
        let mut anim = EntityAnim::new(1, EntityKind::Shulker);
        let mut input = TickInput::new();
        input.pos = [0.2, 64.0, 0.7];
        anim.tick(input.clone());
        assert_eq!(anim.position(1.0), [0.5, 64.0, 0.5]);
        input.pos = [3.2, 64.0, 0.7];
        anim.tick(input);
        assert_eq!(anim.position(1.0), [3.5, 64.0, 0.5]);
        let offset = anim.sample(1.0).extras.render_offset;
        let scale = (4.0f32 / 6.0) * (4.0 / 6.0);
        assert!((offset[0] + 3.0 * scale).abs() < 1e-4, "{offset:?}");
        for _ in 0..6 {
            anim.tick(TickInput {
                pos: [3.2, 64.0, 0.7],
                ..TickInput::new()
            });
        }
        assert_eq!(anim.sample(1.0).extras.render_offset, [0.0; 3]);
    }

    #[test]
    fn walk_position_trails_the_tick_by_one_speed_step() {
        let mut walk = crate::entities::living::WalkAnim::new();
        walk.update(1.0, 0.4, 1.0);
        assert!((walk.position(1.0) - 0.4).abs() < 1e-6);
        assert!((walk.position(0.0) - 0.0).abs() < 1e-6);
        assert!((walk.speed(1.0) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn a_new_entity_does_not_interpolate_out_of_the_origin() {
        let mut anim = EntityAnim::new(7, EntityKind::Pig);
        let mut input = TickInput::new();
        input.pos = [10.0, 64.0, -3.0];
        anim.tick(input);
        assert_eq!(anim.position(0.0), [10.0, 64.0, -3.0]);
    }

    #[test]
    fn head_yaw_is_sampled_relative_to_the_body() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        let mut input = TickInput::new();
        input.y_rot = 350.0;
        input.head_rot = Some(350.0);
        anim.tick(input.clone());
        input.head_rot = Some(10.0);
        for _ in 0..3 {
            anim.tick(input.clone());
        }
        let st = anim.sample(1.0);
        assert!((st.y_rot - 20.0).abs() < 1e-3, "{}", st.y_rot);
    }

    #[test]
    fn the_sheep_wool_nibble_survives_the_sheared_bit() {
        assert_eq!(sheep_wool_color(0x00), 0);
        assert_eq!(sheep_wool_color(0x10), 0);
        assert_eq!(sheep_wool_color(0x0e), 14);
        assert_eq!(sheep_wool_color(0x1f), 15);
    }

    #[test]
    fn walk_target_is_four_times_the_horizontal_step_clamped_to_one() {
        let t = walk_target(EntityKind::Pig, [0.0, 64.0, 0.0], [0.1, 64.0, 0.0]);
        assert!((t - 0.4).abs() < 1e-6, "{t}");
        let t = walk_target(EntityKind::Pig, [0.0, 64.0, 0.0], [0.5, 64.0, 0.0]);
        assert!((t - 1.0).abs() < 1e-6, "{t}");
    }

    #[test]
    fn only_a_flying_animal_counts_its_vertical_step() {
        let up = |kind| walk_target(kind, [0.0, 0.0, 0.0], [0.0, 0.1, 0.0]);
        assert_eq!(up(EntityKind::Pig), 0.0);
        assert!((up(EntityKind::Parrot) - 0.4).abs() < 1e-6);
        assert!((up(EntityKind::Bee) - 0.4).abs() < 1e-6);
    }

    #[test]
    fn the_creaking_clamps_its_walk_target_to_three() {
        let t = walk_target(EntityKind::Creaking, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]);
        assert!((t - 3.0).abs() < 1e-6, "{t}");
    }

    #[test]
    fn a_passenger_has_no_walk_cycle_at_all() {
        let mut anim = EntityAnim::new(1, EntityKind::Pig);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        walk_by(&mut anim, &input, 1.0, 6);
        assert!(anim.sample(1.0).walk_speed > 0.0);
        input.is_passenger = true;
        anim.tick(input);
        let st = anim.sample(1.0);
        assert_eq!(st.walk_speed, 0.0);
        assert_eq!(st.walk_pos, 0.0);
    }

    #[test]
    fn a_baby_runs_its_walk_phase_three_times_as_fast() {
        let mut adult = EntityAnim::new(1, EntityKind::Pig);
        let mut baby = EntityAnim::new(2, EntityKind::Pig);
        let mut input = TickInput::new();
        adult.tick(input.clone());
        walk_by(&mut adult, &input, 1.0, 3);
        input.shared_mut().is_baby = true;
        baby.tick(input.clone());
        walk_by(&mut baby, &input, 1.0, 3);
        assert!((baby.sample(1.0).walk_pos - adult.sample(1.0).walk_pos * 3.0).abs() < 1e-6);
    }

    #[test]
    fn a_swing_holds_at_one_for_an_extra_tick() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        anim.swing_hand(false, SwingAnimation::DEFAULT);
        for expected in [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0] {
            anim.tick(TickInput::new());
            let st = anim.sample(1.0);
            assert!(
                (st.attack_time - expected / 6.0).abs() < 1e-6,
                "{} vs {}",
                st.attack_time,
                expected / 6.0
            );
        }
        anim.tick(TickInput::new());
        assert_eq!(anim.sample(1.0).attack_time, 1.0);
        assert_eq!(anim.sample(1.0).swing_kind, None);
        anim.tick(TickInput::new());
        assert_eq!(anim.sample(1.0).attack_time, 0.0);
    }

    #[test]
    fn a_restart_in_the_first_half_is_ignored() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        anim.swing_hand(false, SwingAnimation::DEFAULT);
        anim.tick(TickInput::new());
        anim.tick(TickInput::new());
        anim.swing_hand(true, SwingAnimation::DEFAULT);
        assert!(!anim.sample(1.0).swing_left);
        for _ in 0..2 {
            anim.tick(TickInput::new());
        }
        anim.swing_hand(true, SwingAnimation::DEFAULT);
        assert!(anim.sample(1.0).swing_left);
    }

    #[test]
    fn a_hit_flashes_red_for_ten_ticks_and_kicks_the_limbs() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        anim.damage();
        anim.tick(TickInput::new());
        assert!(anim.sample(1.0).walk_speed > 0.0);
        for _ in 0..9 {
            assert!(anim.sample(0.0).has_red_overlay);
            anim.tick(TickInput::new());
        }
        assert!(!anim.sample(0.0).has_red_overlay);
    }

    #[test]
    fn the_creeper_fuse_reaches_one_two_ticks_before_the_explosion() {
        let mut anim = EntityAnim::new(1, EntityKind::Creeper);
        let mut input = TickInput::new();
        input.swell_dir = 1;
        for _ in 0..28 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.swell - 1.0).abs() < 1e-6);
    }

    #[test]
    fn the_shulker_shell_eases_toward_its_peek_target() {
        let mut anim = EntityAnim::new(1, EntityKind::Shulker);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        input.peek_target = 1.0;
        anim.tick(input.clone());
        assert!((anim.sample(1.0).extras.peek - 0.05).abs() < 1e-6);
        for _ in 0..19 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.peek - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_resting_paddle_reads_zero_rather_than_its_phase() {
        let mut anim = EntityAnim::new(1, EntityKind::OakBoat);
        let mut input = TickInput::new();
        input.paddling_left = true;
        anim.tick(input.clone());
        anim.tick(input.clone());
        let phase = anim.sample(1.0).extras.paddle_left;
        assert!(
            (phase - 2.0 * std::f32::consts::FRAC_PI_8).abs() < 1e-6,
            "{phase}"
        );
        assert_eq!(anim.sample(1.0).extras.paddle_right, 0.0);
        input.paddling_left = false;
        anim.tick(input);
        assert_eq!(anim.sample(1.0).extras.paddle_left, 0.0);
    }

    #[test]
    fn grazing_holds_the_eating_flag_for_forty_ticks() {
        let mut anim = EntityAnim::new(1, EntityKind::Sheep);
        anim.eat_grass();
        for _ in 0..40 {
            assert!(anim.sample(0.0).extras.eating);
            anim.tick(TickInput::new());
        }
        assert!(!anim.sample(0.0).extras.eating);
    }

    #[test]
    fn a_wolf_shake_runs_for_forty_ticks_and_shades_the_coat() {
        let mut anim = EntityAnim::new(1, EntityKind::Wolf);
        anim.shake_wetness();
        for _ in 0..20 {
            anim.tick(TickInput::new());
        }
        let st = anim.sample(1.0);
        assert!(
            (st.extras.shake_anim - 1.0).abs() < 1e-5,
            "{}",
            st.extras.shake_anim
        );
        assert!(
            (st.extras.wet_shade - 0.875).abs() < 1e-5,
            "{}",
            st.extras.wet_shade
        );
        for _ in 0..20 {
            anim.tick(TickInput::new());
        }
        assert!(anim.sample(1.0).extras.shake_anim > 1.99);
        anim.tick(TickInput::new());
        anim.tick(TickInput::new());
        let st = anim.sample(1.0);
        assert_eq!(st.extras.shake_anim, 0.0);
        assert_eq!(st.extras.wet_shade, 1.0);
    }

    #[test]
    fn the_swim_blend_takes_twelve_ticks_each_way() {
        let mut anim = EntityAnim::new(1, EntityKind::Drowned);
        let mut input = TickInput::new();
        input.pose = Pose::Swimming;
        for _ in 0..12 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.swim_amount - 1.0).abs() < 1e-6);
        input.pose = Pose::Standing;
        for _ in 0..12 {
            anim.tick(input.clone());
        }
        assert_eq!(anim.sample(1.0).extras.swim_amount, 0.0);
    }

    #[test]
    fn a_ravager_stun_decays_into_a_roar() {
        let mut anim = EntityAnim::new(1, EntityKind::Ravager);
        anim.stunned();
        for _ in 0..40 {
            anim.tick(TickInput::new());
        }
        assert_eq!(anim.sample(0.0).extras.stunned_ticks, 0.0);
        anim.tick(TickInput::new());
        let st = anim.sample(0.0);
        assert!(
            (st.extras.roar_animation - 0.05).abs() < 1e-6,
            "{}",
            st.extras.roar_animation
        );
        for _ in 0..19 {
            anim.tick(TickInput::new());
        }
        assert_eq!(anim.sample(0.0).extras.roar_animation, 0.0);
    }

    fn tick_twice(anim: &mut EntityAnim, input: &TickInput, step: [f64; 3]) {
        let mut first = input.clone();
        first.pos = [0.0, 64.0, 0.0];
        anim.tick(first.clone());
        let mut second = first;
        second.pos = [step[0] * 3.0, 64.0 + step[1] * 3.0, step[2] * 3.0];
        anim.tick(second);
    }

    fn walk_by(anim: &mut EntityAnim, input: &TickInput, step: f64, ticks: usize) {
        let mut moving = input.clone();
        for _ in 0..ticks {
            moving.pos[0] += step;
            anim.tick(moving.clone());
        }
    }

    #[test]
    fn the_squid_tentacle_speed_comes_off_the_id_seeded_stream() {
        let anim = EntityAnim::new(0, EntityKind::Squid);
        let expected = 1.0 / (12_263_604.0 / 16_777_216.0 + 1.0) * 0.2;
        assert!(
            (anim.k().tentacle_speed - expected).abs() < 1e-7,
            "{}",
            anim.k().tentacle_speed
        );
    }

    #[test]
    fn a_beached_squid_pitches_nose_down_two_percent_a_tick() {
        let mut anim = EntityAnim::new(1, EntityKind::Squid);
        anim.tick(TickInput::new());
        assert!((anim.sample(1.0).extras.squid_x_body_rot + 1.8).abs() < 1e-5);
        anim.tick(TickInput::new());
        let expected = -1.8 + (-90.0 + 1.8) * 0.02;
        assert!((anim.sample(1.0).extras.squid_x_body_rot - expected).abs() < 1e-4);
        let phase = 2.0 * anim.k().tentacle_speed;
        let angle = phase.sin().abs() * std::f32::consts::FRAC_PI_4;
        assert!((anim.sample(1.0).extras.tentacle_angle - angle).abs() < 1e-6);
    }

    #[test]
    fn a_diving_squid_pitches_toward_its_direction_of_travel() {
        let mut anim = EntityAnim::new(1, EntityKind::Squid);
        let mut input = TickInput::new();
        input.is_in_water = true;
        tick_twice(&mut anim, &input, [0.0, -1.0, 0.0]);
        assert!((anim.sample(1.0).extras.squid_x_body_rot + 18.0).abs() < 1e-3);
        assert_eq!(anim.sample(1.0).extras.squid_z_body_rot, 0.0);
    }

    #[test]
    fn the_squid_stroke_kicks_past_three_quarters_and_then_rolls() {
        let mut anim = EntityAnim::new(1, EntityKind::Squid);
        let mut input = TickInput::new();
        input.is_in_water = true;
        let ticks = (0.75 * std::f32::consts::PI / anim.k().tentacle_speed).ceil() as i32;
        for _ in 0..ticks {
            anim.tick(input.clone());
        }
        assert_eq!(anim.k().squid_rotate_speed, 1.0);
        let before = anim.sample(1.0).extras.squid_z_body_rot;
        anim.tick(input);
        let after = anim.sample(1.0).extras.squid_z_body_rot;
        assert!((after - before - std::f32::consts::PI * 1.5).abs() < 1e-4);
    }

    #[test]
    fn entity_event_19_restarts_the_tentacle_stroke() {
        let mut anim = EntityAnim::new(1, EntityKind::Squid);
        let mut input = TickInput::new();
        input.is_in_water = true;
        for _ in 0..40 {
            anim.tick(input.clone());
        }
        assert!(anim.k().tentacle_movement > 0.0);
        anim.squid_anim_sync();
        assert_eq!(anim.k().tentacle_movement, 0.0);
    }

    #[test]
    fn landing_flattens_a_slime_and_leaving_the_ground_stretches_it() {
        let mut anim = EntityAnim::new(1, EntityKind::Slime);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        input.on_ground = true;
        anim.tick(input.clone());
        assert_eq!(anim.sample(1.0).extras.squish, 0.0);
        anim.tick(input.clone());
        assert!((anim.sample(1.0).extras.squish + 0.15).abs() < 1e-6);
        input.on_ground = false;
        anim.tick(input.clone());
        anim.tick(input);
        assert!(anim.sample(1.0).extras.squish > 0.0);
    }

    #[test]
    fn a_magma_cube_holds_its_squish_longer_than_a_slime() {
        let land = |kind| {
            let mut anim = EntityAnim::new(1, kind);
            let mut input = TickInput::new();
            anim.tick(input.clone());
            input.on_ground = true;
            for _ in 0..4 {
                anim.tick(input.clone());
            }
            anim.sample(1.0).extras.squish
        };
        assert!(land(EntityKind::MagmaCube) < land(EntityKind::Slime));
    }

    #[test]
    fn an_idle_guardian_eases_its_tail_and_raises_its_spikes() {
        let mut anim = EntityAnim::new(1, EntityKind::Guardian);
        let start = anim.k().tail_anim;
        let mut input = TickInput::new();
        input.is_in_water = true;
        anim.tick(input.clone());
        let st = anim.sample(1.0);
        assert!((st.extras.tail_animation - (start + 0.025)).abs() < 1e-6);
        assert!((st.extras.spikes_animation - 0.06).abs() < 1e-6);
    }

    #[test]
    fn a_swimming_guardian_snaps_its_tail_speed_to_four() {
        let mut anim = EntityAnim::new(1, EntityKind::Guardian);
        let start = anim.k().tail_anim;
        let mut input = TickInput::new();
        input.is_in_water = true;
        input.shared_mut().moving = true;
        anim.tick(input.clone());
        assert!((anim.sample(1.0).extras.tail_animation - (start + 4.0)).abs() < 1e-5);
        assert_eq!(anim.sample(1.0).extras.spikes_animation, 0.0);
    }

    #[test]
    fn a_flopping_guardian_beats_its_tail_at_a_fixed_rate() {
        let mut anim = EntityAnim::new(1, EntityKind::Guardian);
        let start = anim.k().tail_anim;
        anim.tick(TickInput::new());
        anim.tick(TickInput::new());
        assert!((anim.sample(1.0).extras.tail_animation - (start + 4.0)).abs() < 1e-5);
    }

    #[test]
    fn an_airborne_parrot_reaches_full_wing_speed_in_one_tick() {
        let mut anim = EntityAnim::new(1, EntityKind::Parrot);
        let input = TickInput::new();
        anim.tick(input.clone());
        let st = anim.sample(1.0);
        assert!((st.extras.flap_speed - 1.0).abs() < 1e-6);
        assert!((st.extras.flap - 1.8).abs() < 1e-6);
        assert!((st.extras.flap_angle - (1.8f32.sin() + 1.0)).abs() < 1e-6);
        assert_eq!(st.extras.parrot_pose, 0);
    }

    #[test]
    fn a_grounded_chicken_folds_its_wings() {
        let mut anim = EntityAnim::new(1, EntityKind::Chicken);
        let mut input = TickInput::new();
        input.on_ground = true;
        anim.tick(input.clone());
        assert_eq!(anim.sample(1.0).extras.flap_speed, 0.0);
        assert_eq!(anim.sample(1.0).extras.flap_angle, 0.0);
        assert!(anim.sample(1.0).extras.flap > 0.0);
    }

    #[test]
    fn a_riding_parrot_folds_its_wings_but_a_riding_chicken_does_not() {
        let speed = |kind| {
            let mut anim = EntityAnim::new(1, kind);
            let mut input = TickInput::new();
            input.is_passenger = true;
            anim.tick(input);
            anim.sample(1.0).extras.flap_speed
        };
        assert_eq!(speed(EntityKind::Parrot), 0.0);
        assert!((speed(EntityKind::Chicken) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_sitting_parrot_reads_the_sitting_pose() {
        let mut anim = EntityAnim::new(1, EntityKind::Parrot);
        let mut input = TickInput::new();
        input.shared_mut().sitting = true;
        anim.tick(input.clone());
        assert_eq!(anim.sample(1.0).extras.parrot_pose, 2);
        input.shared_mut().sitting = false;
        input.on_ground = true;
        anim.tick(input);
        assert_eq!(anim.sample(1.0).extras.parrot_pose, 1);
    }

    #[test]
    fn the_axolotl_water_blend_is_a_sine_ease_over_ten_ticks() {
        let mut anim = EntityAnim::new(1, EntityKind::Axolotl);
        let mut input = TickInput::new();
        input.is_in_water = true;
        for _ in 0..5 {
            anim.tick(input.clone());
        }
        let st = anim.sample(1.0);
        assert!(
            (st.extras.in_water_factor - 0.5).abs() < 1e-6,
            "{}",
            st.extras.in_water_factor
        );
        assert_eq!(st.extras.playing_dead_factor, 0.0);
        assert_eq!(st.extras.on_ground_factor, 0.0);
        for _ in 0..5 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.in_water_factor - 1.0).abs() < 1e-6);
    }

    #[test]
    fn playing_dead_takes_the_axolotl_out_of_every_other_state() {
        let mut anim = EntityAnim::new(1, EntityKind::Axolotl);
        let mut input = TickInput::new();
        input.is_in_water = true;
        for _ in 0..10 {
            anim.tick(input.clone());
        }
        input.playing_dead = true;
        for _ in 0..10 {
            anim.tick(input.clone());
        }
        let st = anim.sample(1.0);
        assert!((st.extras.playing_dead_factor - 1.0).abs() < 1e-6);
        assert_eq!(st.extras.in_water_factor, 0.0);
    }

    #[test]
    fn an_axolotl_on_land_uses_the_ground_blend() {
        let mut anim = EntityAnim::new(1, EntityKind::Axolotl);
        let mut input = TickInput::new();
        input.on_ground = true;
        for _ in 0..10 {
            anim.tick(input.clone());
        }
        let st = anim.sample(1.0);
        assert!((st.extras.on_ground_factor - 1.0).abs() < 1e-6);
        assert_eq!(st.extras.in_water_factor, 0.0);
        assert_eq!(st.extras.moving_factor, 0.0);
    }

    #[test]
    fn a_walking_axolotl_raises_the_moving_blend() {
        let mut anim = EntityAnim::new(1, EntityKind::Axolotl);
        let mut input = TickInput::new();
        input.on_ground = true;
        anim.tick(input.clone());
        walk_by(&mut anim, &input, 1.0, 12);
        assert!((anim.sample(1.0).extras.moving_factor - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_phantom_flap_phase_is_offset_by_three_ticks_per_id() {
        let mut anim = EntityAnim::new(7, EntityKind::Phantom);
        anim.tick(TickInput::new());
        assert!((anim.sample(0.0).extras.flap_time - 22.0).abs() < 1e-6);
    }

    #[test]
    fn a_hovering_dragon_flaps_at_a_tenth_a_tick() {
        let mut anim = EntityAnim::new(1, EntityKind::EnderDragon);
        let mut input = TickInput::new();
        input.shared_mut().dragon_phase = 10;
        anim.tick(input.clone());
        anim.tick(input);
        assert!((anim.sample(1.0).extras.flap_time - 0.2).abs() < 1e-6);
    }

    #[test]
    fn a_still_dragon_flaps_at_the_full_two_tenths() {
        let mut anim = EntityAnim::new(1, EntityKind::EnderDragon);
        let mut input = TickInput::new();
        input.shared_mut().dragon_phase = 0;
        anim.tick(input.clone());
        anim.tick(input);
        assert!((anim.sample(1.0).extras.flap_time - 0.4).abs() < 1e-6);
    }

    #[test]
    fn dragon_sitting_phases_are_the_three_sitting_ordinals_and_the_hover() {
        for phase in [5, 6, 7, 10] {
            assert!(dragon_phase_is_sitting(phase), "{phase}");
        }
        for phase in [0, 1, 2, 3, 4, 8, 9] {
            assert!(!dragon_phase_is_sitting(phase), "{phase}");
        }
    }

    #[test]
    fn the_dragon_history_fills_on_its_first_record() {
        let mut anim = EntityAnim::new(1, EntityKind::EnderDragon);
        let input = TickInput {
            pos: [0.0, 70.0, 0.0],
            y_rot: 30.0,
            ..TickInput::new()
        };
        anim.tick(input.clone());
        let st = anim.sample(0.5);
        let pose = st.extras.dragon.expect("a dragon carries its pose");
        assert_eq!(pose.historical(23).y, 70.0);
        assert_eq!(pose.historical(0).y_rot, 30.0);
        assert_eq!(st.death_time, 0.0);
        anim.tick(TickInput {
            dead: true,
            ..input
        });
        assert_eq!(anim.sample(0.5).death_time, 1.5);
    }

    #[test]
    fn a_knocked_over_bee_rolls_in_five_ticks_and_back_out_in_five() {
        let mut anim = EntityAnim::new(1, EntityKind::Bee);
        let mut input = TickInput::new();
        input.shared_mut().bee_rolling = true;
        for _ in 0..5 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.bee_roll - 1.0).abs() < 1e-6);
        input.shared_mut().bee_rolling = false;
        for _ in 0..5 {
            anim.tick(input.clone());
        }
        assert_eq!(anim.sample(1.0).extras.bee_roll, 0.0);
    }

    #[test]
    fn a_bee_only_counts_as_standing_when_it_is_still() {
        let mut anim = EntityAnim::new(1, EntityKind::Bee);
        let mut input = TickInput::new();
        input.on_ground = true;
        tick_twice(&mut anim, &input, [0.0, 0.0, 0.0]);
        assert!(anim.sample(1.0).extras.on_ground);
        tick_twice(&mut anim, &input, [0.1, 0.0, 0.0]);
        assert!(!anim.sample(1.0).extras.on_ground);
    }

    #[test]
    fn a_rolling_panda_counts_its_roll_out_over_thirty_two_ticks() {
        let mut anim = EntityAnim::new(1, EntityKind::Panda);
        let mut input = TickInput::new();
        input.shared_mut().panda_rolling = true;
        anim.tick(input.clone());
        assert!((anim.sample(0.5).extras.roll_time - 1.5).abs() < 1e-6);
        for _ in 0..31 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(0.0).extras.roll_time - 32.0).abs() < 1e-6);
        anim.tick(input);
        assert_eq!(anim.sample(0.0).extras.roll_time, 0.0);
    }

    #[test]
    fn the_horse_mouth_opens_on_flag_bit_forty() {
        assert!(horse_open_mouth(0x40));
        assert!(!horse_open_mouth(0x3a));
        let mut anim = EntityAnim::new(1, EntityKind::Horse);
        let mut input = TickInput::new();
        input.open_mouth = true;
        anim.tick(input.clone());
        assert!((anim.sample(1.0).extras.feeding_animation - 0.75).abs() < 1e-6);
        input.open_mouth = false;
        for _ in 0..10 {
            anim.tick(input.clone());
        }
        assert_eq!(anim.sample(1.0).extras.feeding_animation, 0.0);
    }

    #[test]
    fn entity_event_one_starts_a_fifteen_tick_rabbit_hop() {
        let mut anim = EntityAnim::new(1, EntityKind::Rabbit);
        anim.jump();
        anim.tick(TickInput::new());
        assert!((anim.sample(0.0).extras.jump_completion - 1.0 / 15.0).abs() < 1e-6);
        for _ in 0..14 {
            anim.tick(TickInput::new());
        }
        assert!((anim.sample(0.0).extras.jump_completion - 1.0).abs() < 1e-6);
        anim.tick(TickInput::new());
        assert_eq!(anim.sample(0.0).extras.jump_completion, 0.0);
    }

    #[test]
    fn a_goat_lowers_its_head_over_twenty_ticks_and_lifts_it_in_ten() {
        let mut anim = EntityAnim::new(1, EntityKind::Goat);
        anim.lower_head(true);
        for _ in 0..20 {
            anim.tick(TickInput::new());
        }
        let full = 30.0f32.to_radians();
        assert!((anim.sample(0.0).extras.ramming_x_head_rot - full).abs() < 1e-6);
        anim.lower_head(false);
        for _ in 0..10 {
            anim.tick(TickInput::new());
        }
        assert_eq!(anim.sample(0.0).extras.ramming_x_head_rot, 0.0);
    }

    #[test]
    fn a_kid_lowers_its_head_further_than_an_adult() {
        let mut anim = EntityAnim::new(1, EntityKind::Goat);
        anim.lower_head(true);
        let mut input = TickInput::new();
        input.shared_mut().is_baby = true;
        for _ in 0..20 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(0.0).extras.ramming_x_head_rot - 52.5f32.to_radians()).abs() < 1e-6);
    }

    #[test]
    fn a_dancing_allay_spins_for_fifteen_ticks_in_every_fifty_five() {
        let mut anim = EntityAnim::new(1, EntityKind::Allay);
        let mut input = TickInput::new();
        input.shared_mut().dancing = true;

        for _ in 0..14 {
            anim.tick(input.clone());
        }
        let st = anim.sample(1.0);
        assert!(st.extras.spinning);
        assert!((st.extras.spinning_progress - 14.0 / 15.0).abs() < 1e-6);

        anim.tick(input.clone());
        assert!(!anim.sample(1.0).extras.spinning);

        for _ in 0..15 {
            anim.tick(input.clone());
        }
        let st = anim.sample(1.0);
        assert!(!st.extras.spinning);
        assert_eq!(st.extras.spinning_progress, 0.0);

        let mut spinning = 0;
        for _ in 0..(55 - 30) {
            anim.tick(input.clone());
        }
        for _ in 0..55 {
            anim.tick(input.clone());
            if anim.sample(1.0).extras.spinning {
                spinning += 1;
            }
        }
        assert_eq!(spinning, 15);
    }

    #[test]
    fn an_allay_raises_its_arms_to_a_held_item_over_five_ticks() {
        let mut anim = EntityAnim::new(1, EntityKind::Allay);
        let mut input = TickInput::new();
        input.shared_mut().main_hand = crate::renderer::anim::HeldItem {
            id: "amethyst_shard",
            count: 1,
            ..crate::renderer::anim::HeldItem::default()
        };
        for _ in 0..5 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.holding_progress - 1.0).abs() < 1e-6);
        input.shared_mut().main_hand = crate::renderer::anim::HeldItem::default();
        for _ in 0..5 {
            anim.tick(input.clone());
        }
        assert_eq!(anim.sample(1.0).extras.holding_progress, 0.0);
    }

    #[test]
    fn a_camel_dash_arms_a_fifty_five_tick_cooldown() {
        let mut anim = EntityAnim::new(1, EntityKind::Camel);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        assert_eq!(anim.sample(0.0).extras.jump_cooldown, 0.0);
        input.shared_mut().dash = true;
        anim.tick(input);
        assert!((anim.sample(0.0).extras.jump_cooldown - 54.0).abs() < 1e-6);
    }

    #[test]
    fn an_arrow_wobbles_for_seven_ticks_after_it_sticks() {
        let mut anim = EntityAnim::new(1, EntityKind::Arrow);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        assert!(anim.sample(0.0).extras.arrow_shake <= 0.0);
        input.shared_mut().in_ground = true;
        anim.tick(input.clone());
        assert!((anim.sample(0.0).extras.arrow_shake - 6.0).abs() < 1e-6);
        for _ in 0..6 {
            anim.tick(input.clone());
        }
        assert!(anim.sample(0.0).extras.arrow_shake <= 0.0);
    }

    #[test]
    fn evoker_fangs_draw_nothing_until_entity_event_four() {
        let mut anim = EntityAnim::new(1, EntityKind::EvokerFangs);
        for _ in 0..5 {
            anim.tick(TickInput::new());
        }
        assert_eq!(anim.sample(0.0).extras.bite_progress, 0.0);
        anim.attack_animation();
        anim.tick(TickInput::new());
        assert!((anim.sample(0.0).extras.bite_progress - 0.05).abs() < 1e-6);
        for _ in 0..20 {
            anim.tick(TickInput::new());
        }
        assert!((anim.sample(0.0).extras.bite_progress - 1.0).abs() < 1e-6);
    }

    #[test]
    fn a_wither_side_head_with_no_target_follows_the_body() {
        let mut anim = EntityAnim::new(1, EntityKind::Wither);
        let mut input = TickInput::new();
        input.y_rot = 90.0;
        anim.tick(input.clone());
        assert!((anim.sample(1.0).extras.head_y_rots[0] - 10.0).abs() < 1e-4);
        for _ in 0..8 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.head_y_rots[0] - 90.0).abs() < 1e-3);
    }

    #[test]
    fn a_wither_side_head_turns_toward_its_own_target() {
        let mut anim = EntityAnim::new(1, EntityKind::Wither);
        let mut input = TickInput::new();
        input.pos = [0.0, 0.0, 0.0];
        input.head_targets[0] = Some([10.0, 2.2, 0.0]);
        anim.tick(input.clone());
        let st = anim.sample(1.0);
        assert!(
            (st.extras.head_y_rots[0] + 10.0).abs() < 1e-4,
            "{}",
            st.extras.head_y_rots[0]
        );
        assert!(st.extras.head_x_rots[0].abs() < 1e-4);
        for _ in 0..9 {
            anim.tick(input.clone());
        }
        assert!((anim.sample(1.0).extras.head_y_rots[0] + 90.0).abs() < 1e-3);
    }

    #[test]
    fn a_wither_head_above_its_target_pitches_down() {
        let mut anim = EntityAnim::new(1, EntityKind::Wither);
        let mut input = TickInput::new();
        input.head_targets[1] = Some([0.0, 0.0, 0.0]);
        input.pos = [0.0, 10.0, 0.0];
        anim.tick(input);
        assert!(anim.sample(1.0).extras.head_x_rots[1] > 0.0);
    }

    #[test]
    fn death_time_counts_up_and_stops_at_twenty() {
        let mut anim = EntityAnim::new(1, EntityKind::Zombie);
        let mut input = TickInput::new();
        input.dead = true;
        for _ in 0..30 {
            anim.tick(input.clone());
        }
        assert_eq!(anim.sample(0.0).death_time, 20.0);
    }

    #[test]
    fn a_warden_roar_starts_on_the_pose_change_and_event_four_replaces_it() {
        use crate::entities::state::anim_slot::warden::{ATTACK, ROAR};
        let mut anim = EntityAnim::new(1, EntityKind::Warden);
        let mut input = TickInput::new();
        anim.tick(input.clone());
        input.pose = Pose::Roaring;
        anim.tick(input.clone());
        let st = anim.sample(0.0);
        assert_eq!(st.extras.anim[ROAR].time_in_millis(st.age_ticks), 50);
        anim.tick(input.clone());
        let st = anim.sample(0.5);
        assert_eq!(st.extras.anim[ROAR].time_in_millis(st.age_ticks), 125);
        anim.attack_animation();
        let st = anim.sample(0.0);
        assert!(!st.extras.anim[ROAR].is_started());
        assert!(st.extras.anim[ATTACK].is_started());
    }

    #[test]
    fn a_rolling_armadillo_hides_after_five_ticks_in_the_state() {
        use crate::entities::state::anim_slot::armadillo::ROLL_UP;
        let mut anim = EntityAnim::new(1, EntityKind::Armadillo);
        let mut input = TickInput::new();
        input.shared_mut().armadillo_state = 1;
        for _ in 0..5 {
            anim.tick(input.clone());
        }
        let st = anim.sample(0.0);
        assert!(!st.extras.hiding_in_shell);
        assert!(st.extras.anim[ROLL_UP].is_started());
        anim.tick(input.clone());
        assert!(anim.sample(0.0).extras.hiding_in_shell);
    }

    #[test]
    fn a_camel_sits_down_holds_the_pose_and_stands_up_from_its_pose_time() {
        use crate::entities::state::anim_slot::camel::{SIT, SIT_POSE, SIT_UP};
        let mut anim = EntityAnim::new(1, EntityKind::Camel);
        let mut input = TickInput::new();
        input.pose = Pose::Sitting;
        input.camel_pose = (true, 10);
        anim.tick(input.clone());
        let st = anim.sample(0.0);
        assert!(st.extras.anim[SIT].is_started());
        assert!(!st.extras.anim[SIT_POSE].is_started());
        input.camel_pose = (true, 45);
        anim.tick(input.clone());
        let st = anim.sample(0.0);
        assert!(!st.extras.anim[SIT].is_started());
        assert!(st.extras.anim[SIT_POSE].is_started());
        input.pose = Pose::Standing;
        input.camel_pose = (false, 5);
        anim.tick(input.clone());
        let st = anim.sample(0.0);
        assert!(!st.extras.anim[SIT_POSE].is_started());
        assert!(st.extras.anim[SIT_UP].is_started());
    }
}
