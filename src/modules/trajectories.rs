use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea_core::position::Vec3;
use azalea_registry::builtin::{EntityKind, ItemKind};

use super::registry::{Id, trajectories as setting};
use super::sent::{Look, distance, ray_entry, view_vector};
use super::store;
use crate::play::interaction::{use_ticks, using_hand};
use crate::renderer::frame_view::FrameView;
use crate::renderer::world_draw::Node;
use crate::session::{Gamemode, InteractionHand, SharedMutex, SlotStack};
use crate::util::projectile::{self, Flight};

type Box3 = ([f64; 3], [f64; 3]);

const TRIDENT_DRAW: i32 = 10;

const ROCKET_TICKS: usize = 51;

const NEAR: f64 = 1.5;

const MARK: f64 = 0.25;
const MARK_THICK: f64 = 0.01;

const FILL: u32 = 0x5000_0000;
const HIT_RGB: u32 = 0xFF_55_55;

#[derive(Clone, Copy)]
struct Shot {
    flight: Flight,
    speed: f64,
    lift: f32,
    inherits: bool,
    ticks: usize,
    wind: bool,
}

impl Shot {
    fn new(flight: Flight, speed: f64) -> Shot {
        Shot {
            flight,
            speed,
            lift: 0.0,
            inherits: true,
            ticks: usize::MAX,
            wind: false,
        }
    }

    fn of(stack: &SlotStack) -> Option<Shot> {
        let shot = match stack.item {
            "bow" => {
                let draw = use_ticks(ItemKind::Bow).filter(|&t| t >= projectile::MIN_DRAW)?;
                Shot::new(projectile::ARROW, projectile::bow_speed(draw))
            }
            "crossbow" if stack.rocket => Shot {
                inherits: false,
                ticks: ROCKET_TICKS,
                ..Shot::new(projectile::ROCKET, projectile::CROSSBOW_ROCKET)
            },
            "crossbow" if stack.charged => Shot {
                inherits: false,
                ..Shot::new(projectile::ARROW, projectile::CROSSBOW_ARROW)
            },
            "trident" => {
                use_ticks(ItemKind::Trident).filter(|&t| t >= TRIDENT_DRAW)?;
                if stack
                    .extra
                    .enchantments
                    .iter()
                    .any(|(id, _)| id == "riptide")
                {
                    return None;
                }
                Shot::new(projectile::ARROW, 2.5)
            }
            "snowball" | "egg" | "blue_egg" | "brown_egg" | "ender_pearl" => {
                Shot::new(projectile::thrown(0.03), 1.5)
            }
            "splash_potion" | "lingering_potion" => Shot {
                lift: -20.0,
                ..Shot::new(projectile::thrown(0.05), 0.5)
            },
            "experience_bottle" => Shot {
                lift: -20.0,
                ..Shot::new(projectile::thrown(0.07), 0.7_f32 as f64)
            },
            "wind_charge" => Shot {
                wind: true,
                ..Shot::new(projectile::WIND_CHARGE, 1.5)
            },
            _ => return None,
        };
        Some(shot)
    }

    fn direction(&self, look: Look) -> [f64; 3] {
        let flat = view_vector(look);
        let up = view_vector(Look {
            pitch: look.pitch + self.lift,
            ..look
        })[1];
        let len = (flat[0] * flat[0] + up * up + flat[2] * flat[2])
            .sqrt()
            .max(1e-9);
        [flat[0] / len, up / len, flat[2] / len]
    }
}

fn stops(kind: EntityKind, living: bool, wind: bool) -> bool {
    match kind {
        EntityKind::EnderDragon => false,
        EntityKind::EndCrystal | EntityKind::WindCharge | EntityKind::BreezeWindCharge => !wind,
        EntityKind::Fireball | EntityKind::ShulkerBullet => true,
        _ => {
            living
                || crate::play::riding::Hull::of(kind).is_some()
                || crate::entities::animation::is_minecart(kind)
        }
    }
}

fn box_at(feet: [f64; 3], width: f32, height: f32) -> Box3 {
    let half = f64::from(width) * 0.5;
    (
        [feet[0] - half, feet[1], feet[2] - half],
        [feet[0] + half, feet[1] + f64::from(height), feet[2] + half],
    )
}

pub fn nodes(view: &FrameView, shared: &SharedMutex, first_person: bool, accent: u32) -> Vec<Node> {
    let s = store();
    if !s.enabled(Id::Trajectories)
        || !view.in_world
        || view.spectate.is_some()
        || view.gamemode == Gamemode::Spectator
    {
        return Vec::new();
    }
    let entities = s.flag(setting::ENTITIES);
    let hand = using_hand();

    let mut boxes: Vec<Box3> = Vec::new();
    let (shot, motion) = {
        let st = shared.lock().unwrap();
        let session = &st.session;
        if session.dead {
            return Vec::new();
        }
        let main = session.hotbar.get(session.hotbar_selected as usize);
        let off = session.hotbar.get(9);
        let shot = match hand {
            Some(InteractionHand::Main) => main.and_then(Shot::of),
            Some(InteractionHand::Off) => off.and_then(Shot::of),
            None => main.and_then(Shot::of).or_else(|| off.and_then(Shot::of)),
        };
        let Some(shot) = shot else {
            return Vec::new();
        };
        if entities {
            for p in &session.other_players {
                if p.health.is_some_and(|h| h <= 0.0) || p.gamemode == Some(Gamemode::Spectator) {
                    continue;
                }
                let [w, h] = p.body.bounding_box;
                boxes.push(box_at(p.anim.position(view.partial), w, h));
            }
        }
        let (a, b) = (session.player_pos_prev, session.player_pos);
        (shot, [b[0] - a[0], b[1] - a[1], b[2] - a[2]])
    };
    if entities {
        let vehicle = crate::client::tracking::local_vehicle_id();
        for e in view.entities.iter() {
            let width = e.bounding_box_width();
            if width > 0.0 && Some(e.id) != vehicle && stops(e.kind, e.is_living(), shot.wind) {
                boxes.push(box_at(
                    e.position(view.partial),
                    width,
                    e.bounding_box_height(),
                ));
            }
        }
    }

    let feet = view.player_lerp;
    let eye = [feet[0], feet[1] + f64::from(view.eye_height), feet[2]];
    let dir = shot.direction(Look::from_camera(view.camera_yaw, view.camera_pitch));
    let motion = if shot.inherits { motion } else { [0.0; 3] };
    let vel = projectile::launch(dir, shot.speed, motion, false);

    let world = crate::client::tracking::current_world()
        .lock()
        .unwrap()
        .clone();
    let Some(world) = world else {
        return Vec::new();
    };
    let (path, end) = trace(&world, &shot, shot.flight.origin(eye), vel, &boxes);

    let through = s.flag(setting::THROUGH_WALLS);
    let rgb = if matches!(end, End::Entity(_)) {
        HIT_RGB
    } else {
        accent & 0xFF_FF_FF
    };
    let width = f64::from(s.num(setting::WIDTH));
    let mut out = Vec::with_capacity(path.len() + 1);
    for pair in path.windows(2) {
        let (mut from, to) = (pair[0], pair[1]);
        if first_person {
            if distance(eye, to) <= NEAR {
                continue;
            }
            let near = distance(eye, from);
            if near < NEAR {
                let part = ((NEAR - near) / distance(from, to).max(1e-9)).min(1.0);
                from = std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part);
            }
        }
        out.push(Node::line(from, to, width, 0xFF00_0000 | rgb, through));
    }
    match end {
        End::Open => {}
        End::Entity((min, max)) => out.push(Node::boxed(min, max, FILL | rgb, through)),
        End::Block { at, normal } => {
            let half: [f64; 3] =
                std::array::from_fn(|i| if normal[i] != 0.0 { MARK_THICK } else { MARK });
            let min = std::array::from_fn(|i| at[i] - half[i]);
            let max = std::array::from_fn(|i| at[i] + half[i]);
            out.push(Node::boxed(min, max, FILL | rgb, through));
        }
    }
    out
}

enum End {
    Open,
    Block { at: [f64; 3], normal: [f64; 3] },
    Entity(Box3),
}

fn trace(
    world: &parking_lot::RwLock<azalea_world::World>,
    shot: &Shot,
    from: [f64; 3],
    vel: [f64; 3],
    boxes: &[Box3],
) -> (Vec<[f64; 3]>, End) {
    let world = crate::client::tracking::read_lock(world, "trajectories");
    let vec = |p: [f64; 3]| Vec3::new(p[0], p[1], p[2]);
    let mut path = vec![from];
    for (k, a, b) in shot.flight.segments(from, vel).take(shot.ticks) {
        let hit = clip(
            &world.chunks,
            ClipContext {
                from: vec(a),
                to: vec(b),
                block_shape_type: BlockShapeType::Collider,
                fluid_pick_type: FluidPickType::None,
                held_item: ItemKind::Air,
                entity: None,
            },
        );
        let end = if hit.miss {
            b
        } else {
            [hit.location.x, hit.location.y, hit.location.z]
        };
        let len = distance(a, end);
        if len > 1e-9 {
            let dir: [f64; 3] = std::array::from_fn(|i| (end[i] - a[i]) / len);
            let m = projectile::margin(k);
            let first = boxes
                .iter()
                .filter_map(|b| {
                    let (min, max) = (b.0.map(|v| v - m), b.1.map(|v| v + m));
                    ray_entry(a, dir, len, min, max).map(|t| (t, *b))
                })
                .min_by(|x, y| x.0.total_cmp(&y.0));
            if let Some((t, hit)) = first {
                path.push(std::array::from_fn(|i| a[i] + dir[i] * t));
                return (path, End::Entity(hit));
            }
        }
        path.push(end);
        if !hit.miss {
            let n = hit.direction.normal_vec3();
            return (
                path,
                End::Block {
                    at: end,
                    normal: [n.x, n.y, n.z],
                },
            );
        }
    }
    (path, End::Open)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lift_goes_into_the_vertical_part() {
        let potion = Shot {
            lift: -20.0,
            ..Shot::new(projectile::thrown(0.05), 0.5)
        };
        let d = potion.direction(Look {
            yaw: 0.0,
            pitch: 0.0,
        });
        let up = 20.0_f64.to_radians().sin();
        assert!((d[1] / d[2] - up).abs() < 1e-6);
        assert!((d[0] * d[0] + d[1] * d[1] + d[2] * d[2] - 1.0).abs() < 1e-9);
    }
}
