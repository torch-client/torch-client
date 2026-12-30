use super::*;

#[test]
fn the_player_box_covers_feet_and_head_cells() {
    let pos = [0.5, 64.0, 0.5];
    assert!(in_player_box(BlockPos::new(0, 64, 0), pos));
    assert!(in_player_box(BlockPos::new(0, 65, 0), pos));
    assert!(!in_player_box(BlockPos::new(0, 66, 0), pos));
    assert!(!in_player_box(BlockPos::new(0, 63, 0), pos));
    assert!(!in_player_box(BlockPos::new(1, 64, 0), pos));
    let edge = [1.0, 64.0, 0.5];
    assert!(
        in_player_box(BlockPos::new(0, 64, 0), edge)
            && in_player_box(BlockPos::new(1, 64, 0), edge)
    );
}

#[test]
fn a_half_turn_at_180_degrees_a_second_is_a_second() {
    assert_eq!(turn_ticks(180.0, 180.0), 20 + TURN_MARGIN);
    assert_eq!(turn_ticks(180.0, 45.0), 80 + TURN_MARGIN);
}

#[test]
fn the_missing_note_names_the_most_needed_first() {
    let note = missing_note(&[
        (ItemKind::OakPlanks, 12),
        (ItemKind::Glass, 3),
        (ItemKind::Stone, 2),
        (ItemKind::Dirt, 1),
    ]);
    assert_eq!(note, "Missing: 12 oak_planks, 3 glass, 2 stone");
}

fn click_on(
    support: BlockPos,
    face: azalea_core::direction::Direction,
    at: [f64; 3],
    yaw: f32,
    pitch: f32,
) -> Click {
    Click {
        hit: BlockHitResult {
            location: azalea_core::position::Vec3::new(at[0], at[1], at[2]),
            miss: false,
            direction: face,
            block_pos: support,
            inside: false,
            world_border: false,
        },
        look: Look { yaw, pitch },
        sneak: false,
    }
}

#[test]
fn a_stair_click_near_a_facing_boundary_is_not_steady() {
    use azalea_core::direction::Direction;
    use azalea_registry::builtin::BlockKind;
    let stone = BlockPos::new(0, 63, 0);
    let world = move |p: BlockPos| {
        Some(if p == stone {
            BlockState::from(BlockKind::Stone)
        } else {
            BlockState::AIR
        })
    };
    let heights = (-64, 384);
    let top = [0.5, 64.0, 0.5];
    let straight = click_on(stone, Direction::Up, top, 0.0, 60.0);
    let edge = click_on(stone, Direction::Up, top, 44.0, 60.0);
    assert!(!sensitive_in(
        world,
        heights,
        ItemKind::OakStairs,
        &straight,
        YAW_MARGIN,
        HIT_MARGIN
    ));
    assert!(sensitive_in(
        world,
        heights,
        ItemKind::OakStairs,
        &edge,
        YAW_MARGIN,
        HIT_MARGIN
    ));
    assert!(sensitive_in(
        world,
        heights,
        ItemKind::OakStairs,
        &straight,
        90.0,
        0.35
    ));
    assert!(!sensitive_in(
        world,
        heights,
        ItemKind::Stone,
        &straight,
        90.0,
        0.35
    ));
}

#[test]
fn a_slab_click_on_the_half_line_is_not_steady() {
    use azalea_core::direction::Direction;
    use azalea_registry::builtin::BlockKind;
    let stone = BlockPos::new(1, 64, 0);
    let world = move |p: BlockPos| {
        Some(if p == stone {
            BlockState::from(BlockKind::Stone)
        } else {
            BlockState::AIR
        })
    };
    let heights = (-64, 384);
    let middle = click_on(stone, Direction::West, [1.0, 64.5, 0.5], 90.0, 0.0);
    let low = click_on(stone, Direction::West, [1.0, 64.15, 0.5], 90.0, 0.0);
    assert!(sensitive_in(
        world,
        heights,
        ItemKind::OakSlab,
        &middle,
        YAW_MARGIN,
        HIT_MARGIN
    ));
    assert!(!sensitive_in(
        world,
        heights,
        ItemKind::OakSlab,
        &low,
        YAW_MARGIN,
        HIT_MARGIN
    ));
}

#[test]
fn failures_in_a_row_trip_and_a_success_resets_them() {
    let cell = BlockPos::new(1, 2, 3);
    let mut fails = Fails::default();
    for _ in 0..FAILS_IN_ROW - 1 {
        assert_eq!(fails.note(false, cell), None);
    }
    assert_eq!(fails.note(true, cell), None);
    assert_eq!(fails.in_row, 0);
    for _ in 0..FAILS_IN_ROW - 1 {
        assert_eq!(fails.note(false, cell), None);
    }
    assert_eq!(fails.note(false, cell), Some(Trip::InRow(FAILS_IN_ROW)));
    assert_eq!(fails.last, Some(cell));
}

#[test]
fn a_mostly_refusing_server_trips_the_window() {
    let cell = BlockPos::new(0, 0, 0);
    let mut fails = Fails::default();
    let mut tripped = None;
    for i in 0..FAIL_WINDOW * 2 {
        if let Some(t) = fails.note(i % 4 == 0, cell) {
            tripped = Some((i, t));
            break;
        }
    }
    let (i, trip) = tripped.expect("the window trips");
    assert!(i < FAIL_WINDOW + 4, "{i}");
    assert!(matches!(trip, Trip::Ratio { ok } if ok == FAIL_WINDOW - FAIL_WINDOW_LIMIT));
    assert!(fails.in_row < FAILS_IN_ROW);
}

#[test]
fn the_failure_line_names_the_cause_and_air_place() {
    let at = BlockPos::new(10, 64, -3);
    assert_eq!(
        trip_note(Trip::InRow(8), at, false),
        "the server did not accept 8 placements in a row; last at 10 64 -3"
    );
    assert!(
        trip_note(Trip::Ratio { ok: 5 }, at, true)
            .ends_with("(Air place is on: air placement is probably blocked here)")
    );
}

#[test]
fn spare_slots_rotate_per_material_and_skip_the_selected_one() {
    let mut spares = Spares::default();
    let a = spares.pick(ItemKind::Stone, 0);
    let b = spares.pick(ItemKind::Dirt, 0);
    assert_ne!(a, b);
    assert_eq!(spares.pick(ItemKind::Stone, 0), a);
    let c = spares.pick(ItemKind::Glass, SPARE_SLOTS[2]);
    assert_ne!(c, SPARE_SLOTS[2]);
}

#[test]
fn ground_is_found_through_air_only() {
    use azalea_registry::builtin::BlockKind;
    let feet = BlockPos::new(0, 70, 0);
    let column = |floor: i32, roof: Option<i32>| {
        move |p: BlockPos| {
            Some(if p.y == floor || Some(p.y) == roof {
                BlockState::from(BlockKind::Stone)
            } else {
                BlockState::AIR
            })
        }
    };
    assert_eq!(
        ground_below(feet, LAND_DEPTH, column(60, None)),
        Some(BlockPos::new(0, 60, 0))
    );
    assert_eq!(ground_below(feet, LAND_DEPTH, column(20, None)), None);
    assert_eq!(ground_below(feet, 5, |_| None), None);
}

#[test]
fn water_is_poured_out_then_every_bucket_refilled() {
    use RefillNext::{Fill, Missing, Pour};
    assert_eq!(refill_next(3, 0, false), Pour);
    assert_eq!(refill_next(1, 2, false), Pour);
    assert_eq!(refill_next(0, 3, false), Fill);
    assert_eq!(refill_next(1, 2, true), Fill);
    assert_eq!(refill_next(2, 1, true), Fill);
    assert_eq!(refill_next(3, 0, true), Pour);
    assert_eq!(refill_next(0, 0, false), Missing);
    assert_eq!(refill_next(0, 0, true), Missing);
}

#[test]
fn lava_is_poured_from_above_or_far_off() {
    let cell = BlockPos::new(0, 64, 0);
    assert!(lava_safe(cell, [1.5, 65.0, 0.5]));
    assert!(!lava_safe(cell, [1.5, 64.0, 0.5]));
    assert!(!lava_safe(cell, [0.5, 61.0, 0.5]));
    assert!(lava_safe(cell, [4.5, 64.0, 0.5]));
    assert!(!lava_safe(cell, [3.5, 64.0, 0.5]));
}

#[test]
fn the_not_built_line_groups_by_block_and_reason() {
    assert_eq!(not_built_line(&[], true), "");
    let at = |x: i32| BlockPos::new(x, 101, 1036);
    let cells = vec![
        ("observer".to_string(), Why::LookUp, at(1040)),
        ("dispenser".to_string(), Why::LookUp, at(1034)),
        ("stone".to_string(), Why::NoSpot, at(1)),
        ("stone".to_string(), Why::NoSpot, at(3)),
        ("stone".to_string(), Why::NoSpot, at(2)),
        ("stone".to_string(), Why::NoSpot, at(4)),
    ];
    assert_eq!(
        not_built_line(&cells, true),
        "Not built: 4 stone (no place to stand) at 1 101 1036, 2 101 1036, 3 101 1036, ...; \
             1 dispenser (needs a look from below) at 1034 101 1036; \
             1 observer (needs a look from below) at 1040 101 1036"
    );
    assert_eq!(
        top_why([Why::LookUp, Why::NoSpot, Why::LookUp].into_iter()),
        Why::LookUp
    );
}

#[test]
fn flush_eyes_keep_the_box_in_the_cell() {
    let p = BlockPos::new(10, 64, -3);
    let eyes = spot::flush_eyes(p, 64.0 + EYE);
    assert_eq!(eyes.len(), 16);
    for (eye, feet, sneak) in &eyes {
        assert!(feet[0] - 0.3 > 10.0 && feet[0] + 0.3 < 11.0);
        assert!(feet[1] - 0.3 > -3.0 && feet[1] + 0.3 < -2.0);
        let height = if *sneak { spot::SNEAK_EYE } else { EYE };
        assert!((eye[1] - (64.0 + height)).abs() < 1e-9);
    }
}

#[test]
fn a_stand_hole_gives_a_look_from_below() {
    let up = |eye: [f64; 3], p: [f64; 3]| -sent::look_at(eye, p).pitch;
    let standing = [1.31, EYE - 1.0, 0.5];
    let sneaking = [1.31, spot::SNEAK_EYE - 1.0, 0.5];
    let under = [0.97, 1.0, 0.5];
    assert!(up(sneaking, under) > 50.0);
    assert!(up(standing, under) < 50.0);
    let corner = [1.31, spot::SNEAK_EYE - 1.0, 0.31];
    let side = [0.97, 0.97, 0.0];
    assert!(up(corner, side) > 50.0);
    assert!(up([1.5, spot::SNEAK_EYE - 1.0, 0.5], [0.5, 1.0, 0.5]) < 50.0);
}

#[test]
fn only_free_standing_blocks_get_supports() {
    use azalea_registry::builtin::BlockKind;
    let s = |k: BlockKind| BlockState::from(k);
    assert!(hangs(s(BlockKind::StoneButton)));
    assert!(hangs(s(BlockKind::Lever)));
    assert!(hangs(s(BlockKind::RedstoneWallTorch)));
    assert!(hangs(s(BlockKind::OakSign)));
    assert!(hangs(s(BlockKind::StonePressurePlate)));
    assert!(!hangs(s(BlockKind::OakTrapdoor)));
    assert!(!hangs(s(BlockKind::Hopper)));
    assert!(!hangs(s(BlockKind::Chest)));
    assert!(!hangs(s(BlockKind::OakLog)));
}
