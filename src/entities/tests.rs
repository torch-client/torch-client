use super::*;

mod display {
    use super::*;

    fn reference(display: &state::DisplayPose, outer: Quat) -> bevy::math::Mat4 {
        use bevy::math::Mat4;
        Mat4::from_quat(outer)
            * Mat4::from_translation(Vec3::from(display.translation))
            * Mat4::from_quat(display_quat(display.left_rotation))
            * Mat4::from_scale(Vec3::from(display.scale))
            * Mat4::from_quat(display_quat(display.right_rotation))
    }

    fn drawn(display: &state::DisplayPose, outer: Quat) -> bevy::math::Mat4 {
        let (transform, leftover) = display_transform(display, outer, Quat::IDENTITY);
        let mut m = transform.to_matrix();
        if let Some(right) = leftover {
            m *= bevy::math::Mat4::from_quat(right);
        }
        m
    }

    fn close(a: bevy::math::Mat4, b: bevy::math::Mat4) -> bool {
        a.to_cols_array()
            .iter()
            .zip(b.to_cols_array().iter())
            .all(|(x, y)| (x - y).abs() < 1.0e-5)
    }

    #[test]
    fn a_uniform_scale_folds_the_right_rotation_away() {
        let right = Quat::from_rotation_x(0.7);
        let display = state::DisplayPose {
            scale: [2.0; 3],
            right_rotation: right.to_array(),
            translation: [1.0, 2.0, 3.0],
            ..state::DisplayPose::default()
        };
        let outer = Quat::from_rotation_y(0.3);
        let (_, leftover) = display_transform(&display, outer, Quat::IDENTITY);
        assert!(leftover.is_none());
        assert!(close(drawn(&display, outer), reference(&display, outer)));
    }

    #[test]
    fn no_right_rotation_folds_at_any_scale() {
        let display = state::DisplayPose {
            scale: [3.0, 0.5, 1.0],
            left_rotation: Quat::from_rotation_z(0.4).to_array(),
            ..state::DisplayPose::default()
        };
        let outer = Quat::from_rotation_y(1.1);
        let (_, leftover) = display_transform(&display, outer, Quat::IDENTITY);
        assert!(leftover.is_none());
        assert!(close(drawn(&display, outer), reference(&display, outer)));
    }

    #[test]
    fn a_shear_is_left_over_and_reproduces_the_reference() {
        let display = state::DisplayPose {
            scale: [2.0, 0.5, 1.0],
            right_rotation: Quat::from_rotation_y(0.9).to_array(),
            translation: [0.0, 1.0, 0.0],
            ..state::DisplayPose::default()
        };
        let outer = Quat::from_rotation_x(0.2);
        let (_, leftover) = display_transform(&display, outer, Quat::IDENTITY);
        assert!(leftover.is_some(), "a shear must not be folded away");
        assert!(close(drawn(&display, outer), reference(&display, outer)));
        let folded = Transform {
            translation: outer * Vec3::from(display.translation),
            rotation: outer * display_quat(display.right_rotation),
            scale: Vec3::from(display.scale),
        };
        assert!(!close(folded.to_matrix(), reference(&display, outer)));
    }

    #[test]
    fn view_range_culls_only_displays() {
        let mut st = EntityState::new(0, EntityKind::BlockDisplay);
        let camera = CameraView::default();
        st.pos = [0.0, 0.0, 100.0];
        assert!(within_view_range(&st, &camera), "a pig is never culled");

        st.extras.shared_mut().display = Some(Box::new(state::Display {
            view_range: 1.0,
            ..state::Display::default()
        }));
        assert!(within_view_range(&st, &camera));
        st.pos = [0.0, 0.0, 65.0];
        assert!(!within_view_range(&st, &camera));
    }
}

mod patch_texture {
    #[test]
    fn names_stop_at_the_cap() {
        let mut seen = std::collections::BTreeSet::new();
        let mut keep = |name: &str| super::keep_name(&mut seen, name.to_owned(), 2);
        assert_eq!(keep("a"), Some("a"));
        assert_eq!(keep("b"), Some("b"));
        assert_eq!(keep("c"), None);
        assert_eq!(keep("a"), Some("a"));
    }
}

mod display_culling {
    use super::*;

    fn part(base: Vec3) -> (Transform, Option<Quat>) {
        let composed = Transform {
            translation: base + Vec3::new(0.3, 1.2, -0.7),
            rotation: Quat::from_euler(EulerRot::YXZ, 0.8, -0.4, 0.2),
            scale: Vec3::new(0.5, 2.0, -1.5),
        };
        (composed, Some(Quat::from_rotation_z(0.6)))
    }

    #[test]
    fn the_local_box_contains_the_world_box() {
        let base = Vec3::new(10.0, 64.0, -20.0);
        let (composed, leftover) = part(base);
        let stored = with_slack(&culling_box(3.0, 2.0, base, &composed, leftover).unwrap());
        let inverse = (composed.to_matrix() * Mat4::from_quat(leftover.unwrap())).inverse();
        for corner in 0..8 {
            let pick = |bit: i32, low: f32, high: f32| if corner & bit == 0 { low } else { high };
            let world = base + Vec3::new(pick(1, -1.5, 1.5), pick(2, 0.0, 2.0), pick(4, -1.5, 1.5));
            let off = (inverse.transform_point3(world) - Vec3::from(stored.center)).abs();
            assert!(
                off.cmple(Vec3::from(stored.half_extents)).all(),
                "{corner}: {off}"
            );
        }
    }

    #[test]
    fn moving_keeps_the_stored_box() {
        let need = |base: Vec3| {
            let (composed, leftover) = part(base);
            culling_box(3.0, 2.0, base, &composed, leftover).unwrap()
        };
        let stored = with_slack(&need(Vec3::new(10.0, 64.0, -20.0)));
        assert!(still_covers(
            &stored,
            &need(Vec3::new(913.37, 71.9, -640.21))
        ));
        let mut other = need(Vec3::ZERO);
        other.half_extents *= 1.1;
        assert!(!still_covers(&stored, &other));
        other.half_extents *= 0.5;
        assert!(!still_covers(&stored, &other));
    }

    #[test]
    fn a_flat_display_has_no_box() {
        let flat = Transform::from_scale(Vec3::new(1.0, 0.0, 1.0));
        assert!(culling_box(1.0, 1.0, Vec3::ZERO, &flat, None).is_none());
    }
}

mod light {
    use super::*;

    #[test]
    fn an_unhit_glow_squid_is_full_bright() {
        assert_eq!(glow_squid_light(0), 15);
    }

    #[test]
    fn a_hit_glow_squid_stays_dark_until_the_last_ten_ticks() {
        assert_eq!(glow_squid_light(100), 0);
        assert_eq!(glow_squid_light(11), 0);
        assert_eq!(glow_squid_light(10), 0);
        assert_eq!(glow_squid_light(5), 7);
        assert_eq!(glow_squid_light(1), 13);
    }

    #[test]
    fn a_display_brightness_override_unpacks_to_its_two_levels() {
        let packed = (7i32 << 4) | (3i32 << 20);
        assert_eq!((packed >> 4) & 15, 7);
        assert_eq!((packed >> 20) & 15, 3);
    }
}
