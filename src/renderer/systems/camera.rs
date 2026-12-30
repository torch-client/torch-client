use super::*;

pub(super) fn place_camera(
    view: &FrameView,
    camera: &CameraView,
    angles: &CameraAngles,
    origin: &mut crate::renderer::RenderOrigin,
    transform: &mut Transform,
    last_zoom: &mut f32,
) {
    if camera.free() {
        let eye = camera.free_eye();
        crate::modules::freecam::publish_eye(eye.to_array(), angles.yaw, angles.pitch);
        origin.follow(eye);
        transform.translation = origin.to_render(eye);
        transform.rotation = angles.rotation();
        return;
    }
    let spectated_angles = view.spectate.map(|s| {
        let (yaw, pitch) = crate::modules::sent::Look {
            yaw: s.y_rot,
            pitch: s.x_rot,
        }
        .camera();
        CameraAngles::of(yaw, pitch)
    });
    let angles = &spectated_angles.unwrap_or_else(|| angles.drawn());
    let (feet, sleeping, bed_orientation, camera_distance) = match view.spectate {
        Some(s) => (s.feet, s.sleeping, s.bed_orientation, s.camera_distance),
        None => (
            local_camera_feet(view),
            view.sleeping,
            view.bed_orientation,
            view.camera_distance,
        ),
    };
    let [ix, iy, iz] = feet;
    let eye_world = DVec3::new(ix, iy + f64::from(view.camera_eye_height), iz);
    origin.follow(eye_world);
    let eye = origin.to_render(eye_world);
    if camera.third_person() {
        let rotation = if camera.mirrored() {
            Quat::from_rotation_y((angles.yaw + 180.0).to_radians())
                * Quat::from_rotation_x((-angles.pitch).to_radians())
        } else {
            angles.rotation()
        };
        let back = -(rotation * Vec3::NEG_Z);
        let entity = match view.spectate {
            Some(s) => azalea::physics::clip::ClipEntity {
                bottom: s.feet[1],
                descending: false,
            },
            None => azalea::physics::clip::ClipEntity {
                bottom: view.player_pos[1],
                descending: view.descending,
            },
        };
        if let Some(zoom) = max_zoom(eye_world, back.as_dvec3(), camera_distance, entity) {
            *last_zoom = zoom;
        }
        let zoom = last_zoom.min(camera_distance);
        transform.translation = eye + back * zoom;
        transform.rotation = rotation;
    } else if sleeping {
        let mc_yaw = match bed_orientation {
            Some(dir) => dir.to_y_rot() - 180.0,
            None => 0.0,
        };
        let bevy_yaw = -mc_yaw - 180.0;
        transform.translation = eye + Vec3::Y * SLEEPING_CAMERA_NUDGE;
        transform.rotation = Quat::from_rotation_y(bevy_yaw.to_radians());
    } else {
        transform.translation = eye;
        transform.rotation = angles.rotation();
    }
}

fn local_camera_feet(view: &FrameView) -> [f64; 3] {
    if view.cart_camera
        && let Some(ride) = &view.cart_ride
        && let Some(at) = ride.view.sample(view.partial)
    {
        return std::array::from_fn(|i| at.pos[i] + (view.player_pos[i] - ride.pos[i]));
    }
    view.player_lerp
}

const CAMERA_CLIP_SPREAD: f64 = 0.1;

fn max_zoom(
    eye: DVec3,
    back: DVec3,
    max: f32,
    entity: azalea::physics::clip::ClipEntity,
) -> Option<f32> {
    use azalea::physics::clip::{BlockShapeType, ClipContext, FluidPickType, clip};
    use azalea_core::position::Vec3 as AzVec3;

    let world = crate::client::tracking::current_world()
        .lock()
        .unwrap()
        .clone()?;
    let world = world.try_read()?;
    let az = |p: DVec3| AzVec3 {
        x: p.x,
        y: p.y,
        z: p.z,
    };
    let mut zoom = max;
    for i in 0..8u32 {
        let corner = |bit: u32| f64::from((i >> bit) & 1) * 2.0 - 1.0;
        let from = eye + DVec3::new(corner(0), corner(1), corner(2)) * CAMERA_CLIP_SPREAD;
        let to = from + back * f64::from(zoom);
        let hit = clip(
            &world.chunks,
            ClipContext {
                from: az(from),
                to: az(to),
                block_shape_type: BlockShapeType::Visual,
                fluid_pick_type: FluidPickType::None,
                held_item: azalea_registry::builtin::ItemKind::Air,
                entity: Some(entity),
            },
        );
        if !hit.miss {
            let at = DVec3::new(hit.location.x, hit.location.y, hit.location.z);
            let dist = at.distance(eye) as f32;
            if dist < zoom {
                zoom = dist;
            }
        }
    }
    Some(zoom)
}

pub(super) fn refresh_frame_view(
    shared: Res<Shared>,
    gui: Res<crate::gui::GuiState>,
    camera: Res<CameraView>,
    mut view: ResMut<FrameView>,
) {
    let mut state = shared.0.lock().unwrap();
    sync_bot_options(&mut state, &gui, &camera);
    view.fill(&state, false);
}

pub enum CameraStart {
    #[allow(dead_code)]
    Active,
    Inactive,
}

pub fn scene_camera(
    order: isize,
    clear_color: ClearColorConfig,
    start: CameraStart,
    layer: usize,
) -> impl Bundle {
    (
        Camera3d::default(),
        Msaa::Off,
        #[cfg(feature = "builtin_shaders")]
        ClusterConfig::None,
        Camera {
            order,
            clear_color,
            is_active: matches!(start, CameraStart::Active),
            ..default()
        },
        Tonemapping::None,
        DebandDither::Disabled,
        RenderLayers::layer(layer),
    )
}

const SLEEPING_CAMERA_NUDGE: f32 = 0.3;

pub fn session_eye_height(session: &crate::session::SessionState) -> f32 {
    session.local_body.eye_height
}

#[derive(Default)]
pub(super) struct ZoomEase(f32);

pub(super) fn apply_fov(
    #[cfg(not(feature = "click_gui"))] keys: Res<ButtonInput<KeyCode>>,
    #[cfg(not(feature = "click_gui"))] buttons: Res<ButtonInput<MouseButton>>,
    state: Res<crate::gui::GuiState>,
    view: Res<FrameView>,
    time: Res<Time>,
    mut ease: Local<ZoomEase>,
    mut camera: Query<&mut Projection, With<WorldCamera>>,
) {
    let Ok(mut projection) = camera.single_mut() else {
        return;
    };
    if let Projection::Perspective(perspective) = &*projection {
        let modifier = view.fov_modifier;

        let zoom = crate::modules::zoom::settings();
        #[cfg(feature = "click_gui")]
        let held = false;
        #[cfg(not(feature = "click_gui"))]
        let held = !state.screen.is_open()
            && state
                .keybinds
                .down(crate::gui::keybinds::Action::Zoom, &keys, &buttons);
        let (target_fov, target) = (zoom.fov, if zoom.on || held { 1.0 } else { 0.0 });
        let step = time.delta_secs() / zoom.duration;
        ease.0 = if ease.0 < target {
            (ease.0 + step).min(target)
        } else {
            (ease.0 - step).max(target)
        };

        let base_fov = state.options.fov as f32 + (target_fov - state.options.fov as f32) * ease.0;
        crate::modules::zoom::set_fov_ratio(base_fov / (state.options.fov as f32).max(1.0));
        let fov = modify_fov_for_death_or_fluid(
            base_fov * modifier,
            &view,
            state.options.fov_effects as f32 / 100.0,
        )
        .to_radians();
        let warp = if crate::renderer::terrain::pack_drawing() {
            Mat4::IDENTITY
        } else {
            spinning_warp(
                view.portal.max(view.nausea),
                view.spin_degrees,
                state.options.screen_effects,
            )
        };
        if (perspective.fov != fov || perspective.view_warp != warp)
            && let Projection::Perspective(perspective) = &mut *projection
        {
            perspective.fov = fov;
            perspective.view_warp = warp;
        }
    }
}

pub(super) fn spinning_warp(strength: f32, degrees: f32, screen_effects: u32) -> Mat4 {
    let scale = crate::gui::screen_effects::screen_effect_scale(screen_effects);
    let intensity = strength * scale * scale;
    if intensity <= 0.0 {
        return Mat4::IDENTITY;
    }
    let skew = 5.0 / (intensity * intensity + 5.0) - intensity * 0.04;
    let skew = skew * skew;
    let axis = Vec3::new(
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    );
    let angle = degrees.to_radians();
    Mat4::from_axis_angle(axis, angle)
        * Mat4::from_scale(Vec3::new(1.0 / skew, 1.0, 1.0))
        * Mat4::from_axis_angle(axis, -angle)
}

pub(crate) fn modify_fov_for_death_or_fluid(
    mut fov: f32,
    view: &FrameView,
    effect_scale: f32,
) -> f32 {
    if view.local.death_time > 0.0 {
        let scale = view.local.death_time.min(20.0);
        fov /= (1.0 - 500.0 / (scale + 500.0)) * 2.0 + 1.0;
    }
    let camera = view.camera_world;
    if crate::util::block_model::eye_fluid_at(camera.x, camera.y, camera.z).is_some() {
        fov *= 1.0 + (0.857_142_87 - 1.0) * effect_scale;
    }
    fov
}
