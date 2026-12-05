use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::app::{App, Plugin};
use azalea::ecs::prelude::*;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::{FallFlying, Sprinting};
use azalea::entity::{
    ActiveEffects, HasClientLoaded, LocalEntity, LookDirection, OnClimbable, Physics,
    PlayerAbilities, Position,
};
use azalea::packet::game::SendGamePacketEvent;
use azalea::physics::client_movement::ClientMovementState;
use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea::physics::collision::BlockWithShape;
use azalea::physics::{PhysicsSystems, ai_step, jump_from_ground, travel::travel};
use azalea::world::{World, WorldName, Worlds};
use azalea_core::entity_id::MinecraftEntityId;
use azalea_core::position::{BlockPos, ChunkPos, Vec3};
use azalea_core::tick::GameTick;
use azalea_protocol::common::movements::MoveFlags;
use azalea_protocol::packets::game::s_move_player_status_only::ServerboundMovePlayerStatusOnly;
use azalea_protocol::packets::game::s_player_command::{Action, ServerboundPlayerCommand};
use azalea_registry::builtin::{ItemKind, MobEffect};

use crate::modules::elytra_fly::{self as module, ElytraMode, YawLock};
use crate::modules::registry::elytra_fly as setting;
use crate::session::{MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SNEAK};

const TAKE_OFF_TICKS: u32 = 8;

const PITCH40_TOP: f32 = -49.0;
const PITCH40_GLIDE: f32 = 32.0;
const PITCH40_SETTLE: (f32, f32) = (0.5, 0.125);
const PITCH40_JITTER: f32 = 3.0;

const LOCK_TURN: f32 = 360.0;

const HOVER_FALL: f64 = -0.1;
const HOVER_SINK: f64 = -0.03;
const HOVER_HEIGHT: f64 = 1.34;

#[derive(Clone, Copy, Debug)]
struct Plan {
    horizontal: Option<(f64, f64)>,
    vertical: Option<(f64, f64)>,
    no_unloaded: bool,
    look_ahead: Option<f64>,
    hover: bool,
}

static PLAN: Mutex<Option<Plan>> = Mutex::new(None);

static STALLED: AtomicBool = AtomicBool::new(false);

#[derive(Resource)]
struct Fly {
    mode: Option<ElytraMode>,
    last_jump: bool,
    jump_timer: u32,
    counting: bool,
    acceleration: f64,
    pitching_down: bool,
    pitch40: f32,
    rubberbanded: bool,
    restart_delay: u32,
    was_gliding: bool,
    insta_drop: bool,
}

impl Default for Fly {
    fn default() -> Fly {
        Fly {
            mode: None,
            last_jump: false,
            jump_timer: 0,
            counting: false,
            acceleration: 0.0,
            pitching_down: true,
            pitch40: PITCH40_GLIDE,
            rubberbanded: false,
            restart_delay: 0,
            was_gliding: false,
            insta_drop: false,
        }
    }
}

pub struct ElytraFlyPlugin;

impl Plugin for ElytraFlyPlugin {
    fn build(&self, app: &mut App) {
        let _ = azalea::physics::travel::set_glide_move_hook(glide_move);

        app.init_resource::<Fly>().add_systems(
            GameTick,
            (
                fly_pre_travel
                    .in_set(PhysicsSystems)
                    .after(ai_step)
                    .after(crate::play::flight::flight_pre_travel)
                    .after(crate::play::elytra::start_fall_flying)
                    .before(travel),
                fly_post_send.after(azalea::movement::send_position),
            ),
        );
    }
}

fn start_packet(entity: Entity, id: MinecraftEntityId) -> SendGamePacketEvent {
    SendGamePacketEvent::new(
        entity,
        ServerboundPlayerCommand {
            id,
            action: Action::StartFallFlying,
            data: 0,
        },
    )
}

fn ground_packet(entity: Entity, horizontal_collision: bool) -> SendGamePacketEvent {
    SendGamePacketEvent::new(
        entity,
        ServerboundMovePlayerStatusOnly {
            flags: MoveFlags {
                on_ground: true,
                horizontal_collision,
            },
        },
    )
}

fn release() {
    *PLAN.lock().unwrap() = None;
    module::set_look(None, None, 0.0);
    module::set_keys(0);
    module::set_hover_clamp(false);
}

fn bounce_conditions(
    abilities: &PlayerAbilities,
    climbing: bool,
    physics: &Physics,
    effects: &ActiveEffects,
) -> bool {
    !abilities.flying
        && crate::client::tracking::local_vehicle_id().is_none()
        && !climbing
        && !physics.is_in_water()
        && (!physics.is_in_lava() || crate::util::wire_before_26_3())
        && !effects.has(MobEffect::Levitation)
}

#[allow(clippy::type_complexity)]
fn fly_pre_travel(
    mut query: Query<
        (
            Entity,
            &MinecraftEntityId,
            &mut FallFlying,
            &mut Physics,
            &mut Sprinting,
            &Position,
            &LookDirection,
            &Inventory,
            &PlayerAbilities,
            &OnClimbable,
            &WorldName,
            &ActiveEffects,
        ),
        (With<LocalEntity>, With<HasClientLoaded>),
    >,
    worlds: Res<Worlds>,
    mut fly: ResMut<Fly>,
    mut commands: Commands,
) {
    let mode = module::mode();
    if mode != fly.mode {
        let gliding = query.iter().any(|q| **q.2);
        let insta = fly.mode.is_some()
            && mode.is_none()
            && gliding
            && crate::modules::store().flag(setting::INSTA_DROP)
            && fly.mode != Some(ElytraMode::Bounce);
        *fly = Fly {
            mode,
            insta_drop: insta || fly.insta_drop,
            was_gliding: gliding,
            ..Fly::default()
        };
        if mode.is_none() {
            release();
        }
    }
    let Some(mode) = mode else {
        return;
    };
    let Some(shared) = crate::SHARED.get() else {
        return;
    };
    let keys = shared.lock().unwrap().move_flags;
    let s = crate::modules::store();
    let mut plan = None;
    let mut look: (Option<f32>, Option<f32>, f32) = (None, None, 0.0);
    let mut held = 0u8;
    module::set_hover_clamp(false);

    for (
        entity,
        id,
        mut fall_flying,
        mut physics,
        mut sprinting,
        position,
        direction,
        inventory,
        abilities,
        climbing,
        world_name,
        effects,
    ) in &mut query
    {
        let glider = module::chest_glider(inventory);
        let jump = keys & MOVE_JUMP != 0;

        if module::take_teleport() {
            fly.acceleration = 0.0;
            if mode == ElytraMode::Bounce {
                fly.rubberbanded = true;
                fly.restart_delay = s.num(setting::RESTART_DELAY) as u32;
                **fall_flying = false;
            }
        }
        if STALLED.swap(false, Relaxed) {
            fly.acceleration = 0.0;
        }

        if mode == ElytraMode::Packet && glider && !physics.on_ground() {
            **fall_flying = true;
        }

        if mode == ElytraMode::Bounce {
            let conditions = bounce_conditions(abilities, **climbing, &physics, effects);
            if fly.was_gliding
                && !**fall_flying
                && !fly.rubberbanded
                && conditions
                && crate::play::elytra::wearing_glider(inventory)
            {
                **fall_flying = true;
                commands.trigger(start_packet(entity, *id));
            }
            if conditions {
                **sprinting = s.flag(setting::SPRINT) || !**fall_flying || physics.on_ground();
                if !fly.rubberbanded {
                    if s.flag(setting::AUTO_JUMP) {
                        held |= MOVE_JUMP;
                    }
                    held |= MOVE_FORWARD;
                    let yaw = direction.y_rot();
                    look.0 = match s.choice(setting::YAW_LOCK) {
                        YawLock::None => None,
                        YawLock::Smart => Some(((yaw + 1.0) / 45.0).round() * 45.0),
                        YawLock::Simple => Some(s.num(setting::YAW)),
                    };
                    look.1 = s.flag(setting::PITCH_LOCK).then(|| s.num(setting::PITCH));
                    look.2 = LOCK_TURN;
                } else if s.flag(setting::RESTART) {
                    if fly.restart_delay > 0 {
                        fly.restart_delay -= 1;
                    } else {
                        commands.trigger(start_packet(entity, *id));
                        fly.rubberbanded = false;
                    }
                }
            }
            if (jump || held & MOVE_JUMP != 0)
                && !**fall_flying
                && !s.flag(setting::MANUAL_TAKEOFF)
                && glider
            {
                commands.trigger(start_packet(entity, *id));
            }
        }

        if mode == ElytraMode::Pitch40 {
            let y = position.y as f32;
            if fly.pitching_down && y <= s.num(setting::PITCH40_LOWER) {
                fly.pitching_down = false;
            } else if !fly.pitching_down && y >= s.num(setting::PITCH40_UPPER) {
                fly.pitching_down = true;
            }
            let speed = s.num(setting::PITCH40_SPEED);
            let jitter = |by: f32, bound: f32| by + bound * (crate::modules::roll(0.0, 1.0) - 0.5);
            if !fly.pitching_down {
                fly.pitch40 -= jitter(speed, PITCH40_JITTER);
                if fly.pitch40 < PITCH40_TOP {
                    fly.pitch40 = PITCH40_TOP;
                    fly.pitching_down = true;
                }
            } else if fly.pitch40 < PITCH40_GLIDE {
                fly.pitch40 += jitter(PITCH40_SETTLE.0, PITCH40_SETTLE.1);
            }
            look = (
                None,
                Some(fly.pitch40),
                (speed + PITCH40_JITTER * 0.5) * 20.0,
            );
        }

        if glider {
            if mode != ElytraMode::Pitch40 {
                if fly.counting {
                    fly.jump_timer += 1;
                }
                let wants = if mode == ElytraMode::Bounce {
                    !s.flag(setting::MANUAL_TAKEOFF)
                } else {
                    s.flag(setting::AUTO_TAKE_OFF)
                };
                if wants && jump {
                    if !fly.last_jump && !**fall_flying {
                        fly.jump_timer = 0;
                        fly.counting = true;
                    }
                    if fly.jump_timer >= TAKE_OFF_TICKS {
                        fly.jump_timer = 0;
                        fly.counting = false;
                        **sprinting = true;
                        jump_from_ground(
                            &mut physics,
                            *position,
                            *direction,
                            Sprinting(true),
                            world_name,
                            &worlds,
                            effects,
                        );
                        commands.trigger(start_packet(entity, *id));
                    }
                }
                fly.last_jump = jump;
            }

            if **fall_flying {
                plan = glide_plan(
                    mode,
                    keys,
                    position.y,
                    direction.y_rot(),
                    &physics,
                    &mut fly,
                    &mut held,
                );
                if plan.is_none() && s.flag(setting::STOP_IN_WATER) && physics.is_in_water() {
                    commands.trigger(start_packet(entity, *id));
                }
            }
        }

        fly.was_gliding = **fall_flying;
    }

    *PLAN.lock().unwrap() = plan;
    module::set_look(look.0, look.1, look.2);
    module::set_keys(held);
}

fn glide_plan(
    mode: ElytraMode,
    keys: u8,
    y: f64,
    yaw: f32,
    physics: &Physics,
    fly: &mut Fly,
    held: &mut u8,
) -> Option<Plan> {
    let s = crate::modules::store();
    let no_unloaded = s.flag(setting::NO_UNLOADED_CHUNKS);
    if mode == ElytraMode::Bounce {
        return Some(Plan {
            horizontal: None,
            vertical: None,
            no_unloaded,
            look_ahead: None,
            hover: false,
        });
    }
    if s.flag(setting::STOP_IN_WATER) && physics.is_in_water() {
        return None;
    }
    let look_ahead = s
        .flag(setting::NO_CRASH)
        .then(|| f64::from(s.num(setting::CRASH_LOOK_AHEAD)));
    let hover =
        s.flag(setting::AUTO_HOVER) && keys & MOVE_SNEAK != 0 && !crate::modules::freecam::active();
    if mode == ElytraMode::Pitch40 {
        return Some(Plan {
            horizontal: None,
            vertical: None,
            no_unloaded,
            look_ahead,
            hover,
        });
    }

    let mut keys = keys;
    if s.flag(setting::AUTO_PILOT) && y > f64::from(s.num(setting::MIN_HEIGHT)) {
        *held |= MOVE_FORWARD;
        keys |= MOVE_FORWARD;
    }

    let horizontal_speed = f64::from(s.num(setting::HORIZONTAL_SPEED));
    let speed = if s.flag(setting::ACCELERATION) {
        if keys & (MOVE_FORWARD | MOVE_BACK | MOVE_LEFT | MOVE_RIGHT) == 0 {
            fly.acceleration = 0.0;
        }
        let step = f64::from(s.num(setting::ACCELERATION_START))
            + f64::from(s.num(setting::ACCELERATION_STEP)) * 0.1;
        fly.acceleration = (fly.acceleration + step).min(horizontal_speed);
        fly.acceleration
    } else {
        fly.acceleration = 0.0;
        horizontal_speed
    };

    let along = if keys & MOVE_FORWARD != 0 {
        1.0
    } else if keys & MOVE_BACK != 0 {
        -1.0
    } else {
        0.0
    };
    let side = if keys & MOVE_RIGHT != 0 {
        1.0
    } else if keys & MOVE_LEFT != 0 {
        -1.0
    } else {
        0.0
    };
    let forward = f64::from(yaw).to_radians();
    let right = forward + std::f64::consts::FRAC_PI_2;
    let mut x = (-forward.sin() * along - right.sin() * side) * speed;
    let mut z = (forward.cos() * along + right.cos() * side) * speed;
    if along != 0.0 && side != 0.0 {
        x *= std::f64::consts::FRAC_1_SQRT_2;
        z *= std::f64::consts::FRAC_1_SQRT_2;
    }

    let vertical_speed = f64::from(s.num(setting::VERTICAL_SPEED));
    let add = if keys & MOVE_JUMP != 0 {
        0.5 * vertical_speed
    } else if keys & MOVE_SNEAK != 0 {
        -0.5 * vertical_speed
    } else {
        0.0
    };

    Some(Plan {
        horizontal: Some((x, z)),
        vertical: Some((f64::from(s.num(setting::FALL_MULTIPLIER)), add)),
        no_unloaded,
        look_ahead,
        hover,
    })
}

fn holds_hover(world: &World, pos: BlockPos) -> bool {
    world
        .get_block_state(pos)
        .is_some_and(|state| !state.collision_shape(pos).is_empty())
        || world
            .get_fluid_state(pos)
            .is_some_and(|fluid| !fluid.is_empty())
}

fn glide_move(world: &World, position: Vec3, velocity: Vec3) -> Option<Vec3> {
    if !module::enabled() {
        return None;
    }
    let plan = (*PLAN.lock().unwrap())?;
    let mut m = velocity;

    if let Some((multiplier, add)) = plan.vertical {
        m.y = if m.y < 0.0 { m.y * multiplier } else { 0.0 } + add;
    }
    if let Some((x, z)) = plan.horizontal {
        m.x = x;
        m.z = z;
    }

    if plan.no_unloaded {
        let ahead = ChunkPos::new(
            ((position.x + m.x) / 16.0).floor() as i32,
            ((position.z + m.z) / 16.0).floor() as i32,
        );
        if world.chunks.get(&ahead).is_none() {
            STALLED.store(true, Relaxed);
            m.x = 0.0;
            m.z = 0.0;
        }
    }

    if let Some(distance) = plan.look_ahead
        && velocity.length_squared() > 0.0
    {
        let ahead = position + velocity.normalize() * distance;
        let hit = clip(
            &world.chunks,
            ClipContext {
                from: position,
                to: Vec3::new(ahead.x, position.y, ahead.z),
                block_shape_type: BlockShapeType::Collider,
                fluid_pick_type: FluidPickType::None,
                held_item: ItemKind::Air,
                entity: None,
            },
        );
        if !hit.miss {
            m.x = 0.0;
            m.z = 0.0;
        }
    }

    if plan.hover {
        let below = BlockPos::from(position).down(1);
        let under = holds_hover(world, below);
        if !under && holds_hover(world, below.down(1)) {
            m.y = HOVER_FALL;
            module::set_hover_clamp(true);
        }
        if under {
            m.y = HOVER_SINK;
            module::set_hover_clamp(true);
            if position.y <= f64::from(below.y) + HOVER_HEIGHT {
                m.y = 0.0;
            }
        }
    }

    Some(m)
}

#[allow(clippy::type_complexity)]
fn fly_post_send(
    mut query: Query<
        (
            Entity,
            &MinecraftEntityId,
            &FallFlying,
            &mut Physics,
            &Inventory,
            Option<&ClientMovementState>,
        ),
        (With<LocalEntity>, With<HasClientLoaded>),
    >,
    mut fly: ResMut<Fly>,
    mut commands: Commands,
) {
    let packet = fly.mode == Some(ElytraMode::Packet);
    if !packet && !fly.insta_drop {
        return;
    }
    for (entity, id, fall_flying, mut physics, inventory, movement) in &mut query {
        let sneak = movement.is_some_and(|m| m.trying_to_crouch);
        if packet && module::chest_glider(inventory) && physics.fall_distance > 0.2 && !sneak {
            physics.velocity = Vec3::ZERO;
            commands.trigger(start_packet(entity, *id));
            commands.trigger(ground_packet(entity, physics.horizontal_collision));
        }
        if fly.insta_drop {
            if **fall_flying {
                physics.velocity = Vec3::ZERO;
                commands.trigger(ground_packet(entity, physics.horizontal_collision));
            } else {
                fly.insta_drop = false;
            }
        }
    }
}
