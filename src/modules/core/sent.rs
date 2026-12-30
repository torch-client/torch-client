use azalea::entity::LastSentPosition;
use azalea::entity::dimensions::EntityDimensions;
use azalea::movement::LastSentLookDirection;
use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
use azalea::{Client, SprintDirection, WalkDirection};
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::Vec3;
use azalea_world::{ChunkStorage, World};

use crate::session::{MOVE_BACK, MOVE_FORWARD, MOVE_LEFT, MOVE_RIGHT, MOVE_SPRINT};
use crate::util::mth::wrap_degrees;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub yaw: f32,
    pub pitch: f32,
}

impl Look {
    pub fn from_camera(yaw: f32, pitch: f32) -> Look {
        Look {
            yaw: -yaw - 180.0,
            pitch: -pitch,
        }
    }

    pub fn camera(self) -> (f32, f32) {
        (-self.yaw - 180.0, -self.pitch)
    }
}

pub fn view_vector(l: Look) -> [f64; 3] {
    let (y, p) = ((l.yaw as f64).to_radians(), (l.pitch as f64).to_radians());
    [-y.sin() * p.cos(), -p.sin(), y.cos() * p.cos()]
}

pub fn alignment(a: Look, b: Look) -> f64 {
    let (a, b) = (view_vector(a), view_vector(b));
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn look_at(eye: [f64; 3], to: [f64; 3]) -> Look {
    let (dx, dy, dz) = (to[0] - eye[0], to[1] - eye[1], to[2] - eye[2]);
    let horizontal = (dx * dx + dz * dz).sqrt();
    Look {
        yaw: (-dx).atan2(dz).to_degrees() as f32,
        pitch: (-dy).atan2(horizontal).to_degrees() as f32,
    }
}

pub fn sent_view(bot: &Client) -> Option<([f64; 3], Look)> {
    let pos = azalea::Vec3::from(&*bot.component::<LastSentPosition>().ok()?);
    let eye_height = bot.component::<EntityDimensions>().ok()?.eye_height as f64;
    let look = {
        let l = bot.component::<LastSentLookDirection>().ok()?;
        Look {
            yaw: l.y_rot,
            pitch: l.x_rot,
        }
    };
    Some(([pos.x, pos.y + eye_height, pos.z], look))
}

pub fn pick_along(
    bot: &Client,
    eye: Vec3,
    look: Look,
    range: f64,
    held_item: azalea_registry::builtin::ItemKind,
    skip: &[azalea::ecs::entity::Entity],
) -> Option<azalea_core::hit_result::HitResult> {
    let mut ecs = bot.ecs.write();
    azalea::interact::pick::pick_from(
        &mut ecs,
        bot.entity,
        eye,
        azalea::entity::LookDirection::new(look.yaw, look.pitch),
        azalea_core::aabb::Aabb { min: eye, max: eye },
        range,
        range,
        held_item,
        skip,
    )
}

pub fn sent_ray(bot: &Client) -> Option<([f64; 3], [f64; 3])> {
    sent_view(bot).map(|(eye, look)| (eye, view_vector(look)))
}

pub const DIRS: [u8; 8] = [
    MOVE_FORWARD,
    MOVE_FORWARD | MOVE_RIGHT,
    MOVE_RIGHT,
    MOVE_BACK | MOVE_RIGHT,
    MOVE_BACK,
    MOVE_BACK | MOVE_LEFT,
    MOVE_LEFT,
    MOVE_FORWARD | MOVE_LEFT,
];

pub const WALK_KEYS: u8 = MOVE_FORWARD | MOVE_BACK | MOVE_LEFT | MOVE_RIGHT;

pub fn move_fix(flags: u8, camera_yaw: f32, sent_yaw: f32) -> u8 {
    let Some(i) = DIRS.iter().position(|&d| d == flags & WALK_KEYS) else {
        return flags;
    };
    let heading = wrap_degrees(i as f32 * 45.0 + camera_yaw - sent_yaw);
    let j = ((heading / 45.0).round() as i32).rem_euclid(8) as usize;
    flags & !WALK_KEYS | DIRS[j]
}

pub fn walk_of(keys: u8) -> (WalkDirection, Option<SprintDirection>) {
    let (fwd, back) = (keys & MOVE_FORWARD != 0, keys & MOVE_BACK != 0);
    let (left, right) = (keys & MOVE_LEFT != 0, keys & MOVE_RIGHT != 0);
    let walk = match (fwd, back, left, right) {
        (true, false, false, false) => WalkDirection::Forward,
        (false, true, false, false) => WalkDirection::Backward,
        (false, false, true, false) => WalkDirection::Left,
        (false, false, false, true) => WalkDirection::Right,
        (true, false, true, false) => WalkDirection::ForwardLeft,
        (true, false, false, true) => WalkDirection::ForwardRight,
        (false, true, true, false) => WalkDirection::BackwardLeft,
        (false, true, false, true) => WalkDirection::BackwardRight,
        _ => WalkDirection::None,
    };
    let sprint = (keys & MOVE_SPRINT != 0)
        .then_some(match walk {
            WalkDirection::Forward => Some(SprintDirection::Forward),
            WalkDirection::ForwardLeft => Some(SprintDirection::ForwardLeft),
            WalkDirection::ForwardRight => Some(SprintDirection::ForwardRight),
            _ => None,
        })
        .flatten();
    (walk, sprint)
}

pub fn keys_toward(dx: f64, dz: f64, yaw: f32) -> Option<u8> {
    if dx * dx + dz * dz < 1e-8 {
        return None;
    }
    let heading = ((-dx).atan2(dz).to_degrees() as f32) - yaw;
    let i = ((wrap_degrees(heading) / 45.0).round() as i32).rem_euclid(8) as usize;
    Some(DIRS[i])
}

pub fn eye_next_tick(bot: &Client) -> Option<[f64; 3]> {
    let eye = bot.eye_position().ok()?;
    let v = bot
        .component::<azalea::entity::Physics>()
        .map_or(Default::default(), |p| p.velocity);
    Some([eye.x + v.x, eye.y + v.y, eye.z + v.z])
}

pub fn centre(min: [f64; 3], max: [f64; 3]) -> [f64; 3] {
    [
        (min[0] + max[0]) * 0.5,
        (min[1] + max[1]) * 0.5,
        (min[2] + max[2]) * 0.5,
    ]
}

pub fn cos_toward(forward: [f64; 3], eye: [f64; 3], to: [f64; 3]) -> Option<f64> {
    let d = [to[0] - eye[0], to[1] - eye[1], to[2] - eye[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (len > 1e-6).then(|| {
        ((forward[0] * d[0] + forward[1] * d[1] + forward[2] * d[2]) / len).clamp(-1.0, 1.0)
    })
}

pub fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

#[inline]
pub fn outline_trace(w: &World, from: [f64; 3], to: [f64; 3]) -> BlockHitResult {
    outline_clip(&w.chunks, from, to)
}

#[inline]
pub fn outline_clip(chunks: &ChunkStorage, from: [f64; 3], to: [f64; 3]) -> BlockHitResult {
    clip(
        chunks,
        ClipContext {
            from: Vec3::new(from[0], from[1], from[2]),
            to: Vec3::new(to[0], to[1], to[2]),
            block_shape_type: BlockShapeType::Outline,
            fluid_pick_type: FluidPickType::None,
            held_item: azalea_registry::builtin::ItemKind::Air,
            entity: None,
        },
    )
}

pub fn box_distance(p: [f64; 3], min: [f64; 3], max: [f64; 3]) -> f64 {
    let d = |i: usize| (min[i] - p[i]).max(0.0).max(p[i] - max[i]);
    (d(0) * d(0) + d(1) * d(1) + d(2) * d(2)).sqrt()
}

pub fn ray_hits(origin: [f64; 3], dir: [f64; 3], len: f64, min: [f64; 3], max: [f64; 3]) -> bool {
    ray_entry(origin, dir, len, min, max).is_some()
}

pub fn ray_entry(
    origin: [f64; 3],
    dir: [f64; 3],
    len: f64,
    min: [f64; 3],
    max: [f64; 3],
) -> Option<f64> {
    let (mut near, mut far) = (0.0_f64, len);
    for i in 0..3 {
        if dir[i].abs() < 1e-12 {
            if origin[i] < min[i] || origin[i] > max[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((min[i] - origin[i]) / dir[i], (max[i] - origin[i]) / dir[i]);
        near = near.max(a.min(b));
        far = far.min(a.max(b));
        if near > far {
            return None;
        }
    }
    Some(near)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looking_at_a_point_faces_it() {
        for (yaw, pitch) in [(0.0, 0.0), (90.0, 30.0), (-135.0, -45.0), (179.0, 80.0)] {
            let v = view_vector(Look { yaw, pitch });
            let eye = [1.0, 64.0, -2.0];
            let to = [
                eye[0] + v[0] * 5.0,
                eye[1] + v[1] * 5.0,
                eye[2] + v[2] * 5.0,
            ];
            let got = look_at(eye, to);
            assert!(wrap_degrees(got.yaw - yaw).abs() < 1e-3, "{yaw} -> {got:?}");
            assert!((got.pitch - pitch).abs() < 1e-3, "{pitch} -> {got:?}");
        }
    }

    #[test]
    fn the_view_vector_matches_vanilla() {
        let close = |a: [f64; 3], b: [f64; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-9);
        assert!(close(
            view_vector(Look {
                yaw: 0.0,
                pitch: 0.0
            }),
            [0.0, 0.0, 1.0]
        ));
        assert!(close(
            view_vector(Look {
                yaw: 90.0,
                pitch: 0.0
            }),
            [-1.0, 0.0, 0.0]
        ));
        assert!(close(
            view_vector(Look {
                yaw: 0.0,
                pitch: 90.0
            }),
            [0.0, -1.0, 0.0]
        ));
    }

    #[test]
    fn move_fix_keeps_the_heading() {
        assert_eq!(move_fix(MOVE_FORWARD, 0.0, 90.0), MOVE_LEFT);
        assert_eq!(move_fix(MOVE_FORWARD, 0.0, 0.0), MOVE_FORWARD);
        assert_eq!(move_fix(MOVE_FORWARD, 0.0, 180.0), MOVE_BACK);
        assert_eq!(
            move_fix(MOVE_RIGHT, 30.0, 30.0 + 45.0),
            MOVE_FORWARD | MOVE_RIGHT
        );
        let jump = crate::session::MOVE_JUMP;
        assert_eq!(move_fix(MOVE_FORWARD | jump, 0.0, 90.0), MOVE_LEFT | jump);
        assert_eq!(move_fix(jump, 0.0, 90.0), jump);
        assert_eq!(
            move_fix(MOVE_FORWARD | MOVE_BACK, 0.0, 90.0),
            MOVE_FORWARD | MOVE_BACK
        );
    }

    #[test]
    fn keys_toward_a_direction() {
        assert_eq!(keys_toward(0.0, 1.0, 0.0), Some(MOVE_FORWARD));
        assert_eq!(keys_toward(0.0, -1.0, 0.0), Some(MOVE_BACK));
        assert_eq!(keys_toward(-1.0, 0.0, 0.0), Some(MOVE_RIGHT));
        assert_eq!(keys_toward(1.0, 0.0, 0.0), Some(MOVE_LEFT));
        assert_eq!(keys_toward(-1.0, 1.0, 0.0), Some(MOVE_FORWARD | MOVE_RIGHT));
        assert_eq!(keys_toward(0.0, 0.0, 0.0), None);
    }
}
