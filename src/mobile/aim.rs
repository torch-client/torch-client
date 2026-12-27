use bevy::math::{DVec3, Mat4, Quat, Vec2, Vec3};
use bevy::prelude::*;

use crate::renderer::FrameView;
use crate::session::TapRay;

#[derive(Clone, Copy)]
pub struct Aim {
    eye: DVec3,
    rotation: Quat,
    fov: f32,
    warp: Mat4,
    size: Vec2,
}

impl Aim {
    pub fn new(view: &FrameView, projection: &Projection, size: Vec2) -> Option<Aim> {
        let Projection::Perspective(p) = projection else {
            return None;
        };
        Some(Aim {
            eye: view.camera_world,
            rotation: view.camera_rotation * view.hurt_tilt.inverse(),
            fov: p.fov,
            warp: p.view_warp,
            size,
        })
    }

    pub fn ray(&self, pos: Vec2) -> Option<TapRay> {
        let tan = (self.fov * 0.5).tan();
        let ndc = Vec2::new(pos.x / self.size.x, pos.y / self.size.y) * 2.0 - Vec2::ONE;
        let drawn = Vec3::new(ndc.x * tan * self.size.x / self.size.y, -ndc.y * tan, -1.0);
        let dir = self.rotation * self.warp.inverse().transform_vector3(drawn);
        let dir = dir.as_dvec3().try_normalize()?;
        Some(TapRay {
            eye: self.eye.to_array(),
            dir: dir.to_array(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = Vec2::new(480.0, 216.0);

    fn aim(rotation: Quat, warp: Mat4) -> Aim {
        Aim {
            eye: DVec3::new(10.0, 70.0, -5.0),
            rotation,
            fov: 70f32.to_radians(),
            warp,
            size: SIZE,
        }
    }

    fn dir(ray: TapRay) -> Vec3 {
        DVec3::from_array(ray.dir).as_vec3()
    }

    #[test]
    fn the_centre_is_straight_ahead() {
        let turn = Quat::from_rotation_y(0.7) * Quat::from_rotation_x(-0.3);
        let ray = aim(turn, Mat4::IDENTITY).ray(SIZE / 2.0).unwrap();
        assert!(dir(ray).distance(turn * Vec3::NEG_Z) < 1e-5);
        assert_eq!(ray.eye, [10.0, 70.0, -5.0]);
    }

    #[test]
    fn a_ray_projects_back_to_the_finger() {
        let turn = Quat::from_rotation_y(-1.1) * Quat::from_rotation_x(0.4);
        let warp = Mat4::from_rotation_z(0.2) * Mat4::from_scale(Vec3::new(1.3, 1.0, 1.0));
        let a = aim(turn, warp);
        let clip = Mat4::perspective_infinite_reverse_rh(a.fov, SIZE.x / SIZE.y, 0.05) * warp;
        for finger in [
            Vec2::new(12.0, 9.0),
            Vec2::new(400.0, 30.0),
            Vec2::new(77.0, 200.0),
        ] {
            let view = turn.inverse() * dir(a.ray(finger).unwrap()) * 4.0;
            let ndc = clip.project_point3(view);
            let back = Vec2::new((ndc.x + 1.0) * SIZE.x, (1.0 - ndc.y) * SIZE.y) / 2.0;
            assert!(back.distance(finger) < 1e-2, "{finger} came back as {back}");
        }
    }
}
