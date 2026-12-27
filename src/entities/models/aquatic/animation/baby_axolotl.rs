#![allow(clippy::excessive_precision)]

use crate::entities::keyframe::{
    AnimationDefinition, CATMULL, LINEAR, degree_vec, k, pos, pos_vec, rot, scale, scale_vec,
};

pub static BABY_AXOLOTL_IDLE_FLOOR: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.88,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(2.8, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_front_leg",
            &[k(0.0, degree_vec(160.0, -10.0, -37.5), CATMULL)],
        ),
        pos("right_front_leg", &[k(0.0, pos_vec(0.2, 0.0, 0.0), LINEAR)]),
        rot(
            "right_hind_leg",
            &[k(1.72, degree_vec(360.0, 0.0, -45.0), CATMULL)],
        ),
        rot(
            "left_front_leg",
            &[k(0.0, degree_vec(160.0, 10.0, 37.5), CATMULL)],
        ),
        pos("left_front_leg", &[k(0.0, pos_vec(-0.2, 0.0, 0.0), LINEAR)]),
        rot(
            "left_hind_leg",
            &[k(0.0, degree_vec(0.0, 0.0, 37.5), CATMULL)],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(0.0, 10.0, 0.0), CATMULL),
                k(0.72, degree_vec(0.0, -14.0, 0.0), LINEAR),
                k(0.96, degree_vec(0.0, -21.0, 0.0), LINEAR),
                k(1.4, degree_vec(0.0, -25.0, 0.0), CATMULL),
                k(2.04, degree_vec(0.0, -16.75, 0.0), CATMULL),
                k(2.84, degree_vec(0.0, 10.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.04, degree_vec(0.0, 0.0, -6.0), CATMULL),
                k(1.32, degree_vec(-6.45, -1.45, -6.5), LINEAR),
                k(1.48, degree_vec(-6.45, -1.45, -6.5), LINEAR),
                k(2.84, degree_vec(0.0, 0.0, -6.0), CATMULL),
            ],
        ),
        rot(
            "left_gills",
            &[
                k(0.0, degree_vec(0.0, 38.0, 0.0), CATMULL),
                k(1.28, degree_vec(0.0, 45.5, 0.0), CATMULL),
                k(1.64, degree_vec(0.0, 45.5, 0.0), CATMULL),
                k(2.8, degree_vec(0.0, 38.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_gills",
            &[
                k(0.04, degree_vec(0.0, -50.0, 0.0), CATMULL),
                k(1.32, degree_vec(0.0, -59.0, 0.0), CATMULL),
                k(1.6, degree_vec(0.0, -59.0, 0.0), CATMULL),
                k(2.84, degree_vec(0.0, -50.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "top_gills",
            &[
                k(0.0, degree_vec(33.0, 0.0, 0.0), CATMULL),
                k(1.28, degree_vec(47.4, 0.0, 0.0), CATMULL),
                k(1.64, degree_vec(47.4, 0.0, 0.0), CATMULL),
                k(2.8, degree_vec(33.0, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};

pub static IDLE_FLOOR_UNDERWATER: AnimationDefinition = AnimationDefinition {
    length_seconds: 5.12,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(5.12, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 1.5, 0.0), CATMULL),
                k(5.12, pos_vec(0.0, 1.5, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_front_leg",
            &[k(5.04, degree_vec(190.0, -15.0, -30.0), CATMULL)],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.3, 0.0, 0.5), CATMULL),
                k(5.12, pos_vec(0.3, 0.0, 0.5), CATMULL),
            ],
        ),
        rot(
            "right_hind_leg",
            &[k(0.0, degree_vec(360.0, 0.0, -30.0), CATMULL)],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.18, 0.0, 0.0), LINEAR),
                k(5.12, pos_vec(0.18, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_front_leg",
            &[k(5.04, degree_vec(190.0, 18.0, 30.0), CATMULL)],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(-0.1, 0.0, 0.5), CATMULL),
                k(5.12, pos_vec(-0.1, 0.0, 0.5), CATMULL),
            ],
        ),
        rot(
            "left_hind_leg",
            &[k(5.04, degree_vec(180.0, 0.0, 30.0), CATMULL)],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(-0.2, 0.0, 0.0), LINEAR),
                k(5.12, pos_vec(-0.2, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.04, degree_vec(0.0, -12.0, 0.0), CATMULL),
                k(2.56, degree_vec(0.0, 12.0, 0.0), CATMULL),
                k(5.12, degree_vec(0.0, -12.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_gills",
            &[
                k(0.0, degree_vec(0.0, 10.0, 0.0), CATMULL),
                k(3.12, degree_vec(0.0, -16.0, 0.0), CATMULL),
                k(5.12, degree_vec(0.0, 10.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_gills",
            &[
                k(0.0, degree_vec(0.0, -16.0, 0.0), CATMULL),
                k(2.08, degree_vec(0.0, 12.0, 0.0), CATMULL),
                k(5.12, degree_vec(0.0, -16.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "top_gills",
            &[
                k(0.0, degree_vec(10.0, 0.0, 0.0), CATMULL),
                k(2.56, degree_vec(-16.0, 0.0, 0.0), CATMULL),
                k(5.12, degree_vec(10.0, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};

pub static IDLE_UNDERWATER: AnimationDefinition = AnimationDefinition {
    length_seconds: 5.2,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(-8.9, 0.0, 0.0), CATMULL),
                k(2.6, degree_vec(-2.6, 0.0, 0.0), CATMULL),
                k(5.2, degree_vec(-8.9, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(2.6, pos_vec(0.0, -0.5, 0.0), CATMULL),
                k(5.2, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(-5.0, -20.0, -55.0), CATMULL),
                k(2.6, degree_vec(1.0, -20.0, -65.0), CATMULL),
                k(5.2, degree_vec(-5.0, -20.0, -55.0), CATMULL),
            ],
        ),
        pos(
            "right_front_leg",
            &[k(0.0, pos_vec(0.15, -0.3391, 0.0876), CATMULL)],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(60.0, -60.0, 15.0), CATMULL),
                k(2.6, degree_vec(75.0, -60.0, 0.0), CATMULL),
                k(5.2, degree_vec(60.0, -60.0, 15.0), CATMULL),
            ],
        ),
        pos(
            "right_hind_leg",
            &[k(5.2, pos_vec(0.0, -0.4, 0.0), CATMULL)],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(0.0, 20.0, 50.0), CATMULL),
                k(2.6, degree_vec(0.0, 20.0, 60.0), CATMULL),
                k(5.2, degree_vec(0.0, 20.0, 50.0), CATMULL),
            ],
        ),
        pos(
            "left_front_leg",
            &[k(2.68, pos_vec(-0.15, -0.4, 0.3), CATMULL)],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(-135.0, -50.0, -330.0), CATMULL),
                k(2.6, degree_vec(-160.0, -60.0, -295.0), CATMULL),
                k(5.2, degree_vec(-135.0, -50.0, -330.0), CATMULL),
            ],
        ),
        pos("left_hind_leg", &[k(5.2, pos_vec(0.0, -0.5, 0.0), CATMULL)]),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(0.0, 15.0, 0.0), CATMULL),
                k(2.6, degree_vec(0.0, -32.0, 0.0), CATMULL),
                k(5.2, degree_vec(0.0, 15.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(11.7, 0.0, 0.0), CATMULL),
                k(2.6, degree_vec(2.4, 0.0, 0.0), CATMULL),
                k(5.2, degree_vec(11.7, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_gills",
            &[
                k(0.0, degree_vec(0.0, -25.6, 0.0), CATMULL),
                k(3.12, degree_vec(0.0, 16.0, 0.0), CATMULL),
                k(5.2, degree_vec(0.0, -25.6, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_gills",
            &[
                k(0.0, degree_vec(0.0, 23.0, 0.0), CATMULL),
                k(2.08, degree_vec(0.0, -26.0, 0.0), CATMULL),
                k(5.2, degree_vec(0.0, 23.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "top_gills",
            &[
                k(0.0, degree_vec(-19.2, 0.0, 0.0), CATMULL),
                k(2.6, degree_vec(12.3, 0.0, 0.0), CATMULL),
                k(5.2, degree_vec(-19.2, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};

pub static BABY_AXOLOTL_SWIM: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.0,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(8.0, 0.0, 0.0), CATMULL),
                k(0.24, degree_vec(12.0, 0.0, 0.0), CATMULL),
                k(0.68, degree_vec(-7.5, 0.0, 0.0), CATMULL),
                k(1.0, degree_vec(8.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.52, pos_vec(0.0, -1.0, 0.0), CATMULL),
                k(0.96, pos_vec(0.0, -0.05, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(310.0, 70.0, 400.0), CATMULL),
                k(0.24, degree_vec(330.0, 70.0, 420.0), CATMULL),
                k(0.52, degree_vec(290.0, 65.0, 384.0), CATMULL),
                k(0.76, degree_vec(290.0, 70.0, 380.0), CATMULL),
                k(0.96, degree_vec(310.0, 70.0, 400.0), CATMULL),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(105.0, -95.0, 180.0), CATMULL),
                k(0.28, degree_vec(105.0, -85.0, 180.0), CATMULL),
                k(0.52, degree_vec(105.0, -80.0, 180.0), CATMULL),
                k(0.76, degree_vec(105.0, -95.0, 180.0), CATMULL),
                k(0.96, degree_vec(105.0, -95.0, 180.0), CATMULL),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-50.0, -70.0, -40.0), CATMULL),
                k(0.52, degree_vec(-60.0, -68.0, -30.0), CATMULL),
                k(0.76, degree_vec(-55.0, -70.0, -30.0), CATMULL),
                k(0.96, degree_vec(-50.0, -70.0, -40.0), CATMULL),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(70.0, -80.0, 15.0), CATMULL),
                k(0.28, degree_vec(130.0, -80.0, -45.0), CATMULL),
                k(0.52, degree_vec(120.0, -70.0, -35.0), CATMULL),
                k(0.76, degree_vec(80.0, -70.0, 5.0), CATMULL),
                k(0.96, degree_vec(70.0, -80.0, 15.0), CATMULL),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(0.0, 15.0, 0.0), CATMULL),
                k(0.52, degree_vec(0.0, -15.0, 0.0), CATMULL),
                k(0.96, degree_vec(0.0, 13.36, 0.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(-7.5, 0.0, 0.0), CATMULL),
                k(0.28, degree_vec(-13.9, 0.0, 0.0), CATMULL),
                k(0.72, degree_vec(14.23, 0.0, 0.0), CATMULL),
                k(1.0, degree_vec(-7.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_gills",
            &[
                k(0.0, degree_vec(0.0, -72.0, 0.0), CATMULL),
                k(0.2, degree_vec(0.0, -79.9, 0.0), CATMULL),
                k(0.64, degree_vec(0.0, -38.1, 0.0), CATMULL),
                k(0.96, degree_vec(0.0, -72.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_gills",
            &[
                k(0.0, degree_vec(0.0, 72.0, 0.0), CATMULL),
                k(0.2, degree_vec(0.0, 86.5, 0.0), CATMULL),
                k(0.64, degree_vec(0.0, 26.7, 0.0), CATMULL),
                k(0.96, degree_vec(0.0, 72.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "top_gills",
            &[
                k(0.0, degree_vec(-57.0, 0.0, 0.0), CATMULL),
                k(0.2, degree_vec(-68.7, 0.0, 0.0), CATMULL),
                k(0.64, degree_vec(-24.2, 0.0, 0.0), CATMULL),
                k(0.96, degree_vec(-57.0, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};

pub static AXOLOTL_WALK_FLOOR: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.72,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.72, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(2.5, 10.0, -30.0), CATMULL),
                k(1.32, degree_vec(2.5, -22.5, -30.0), CATMULL),
                k(2.72, degree_vec(2.5, 10.0, -30.0), CATMULL),
            ],
        ),
        pos(
            "right_front_leg",
            &[k(1.92, pos_vec(0.5, 0.0, 0.8), CATMULL)],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(260.0, -10.0, 230.0), CATMULL),
                k(1.32, degree_vec(90.0, -20.0, 50.0), CATMULL),
                k(2.72, degree_vec(260.0, -10.0, 230.0), CATMULL),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.5, 0.0, 0.0), CATMULL),
                k(2.72, pos_vec(0.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-2.5, 32.5, 30.0), CATMULL),
                k(1.32, degree_vec(-2.5, -12.0, 30.0), CATMULL),
                k(2.72, degree_vec(-2.5, 32.5, 30.0), CATMULL),
            ],
        ),
        pos(
            "left_front_leg",
            &[k(0.0, pos_vec(-0.5, 0.0, 0.7), CATMULL)],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(-2.5, -30.0, 30.0), CATMULL),
                k(1.32, degree_vec(2.5, 12.0, 30.0), CATMULL),
                k(2.72, degree_vec(-2.5, -30.0, 30.0), CATMULL),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(-0.5, 0.0, 0.0), CATMULL),
                k(2.72, pos_vec(-0.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(0.0, -10.0, 0.0), CATMULL),
                k(1.32, degree_vec(0.0, 10.0, 0.0), CATMULL),
                k(2.72, degree_vec(0.0, -10.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, -7.5, 0.0), CATMULL),
                k(1.32, degree_vec(0.0, 6.7, 0.0), CATMULL),
                k(2.72, degree_vec(0.0, -7.5, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_gills",
            &[
                k(0.0, degree_vec(0.0, 38.1, 0.0), CATMULL),
                k(1.08, degree_vec(0.0, 45.6, 0.0), CATMULL),
                k(1.44, degree_vec(0.0, 45.6, 0.0), CATMULL),
                k(2.72, degree_vec(0.0, 38.1, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_gills",
            &[
                k(0.0, degree_vec(0.0, -50.0, 0.0), CATMULL),
                k(1.08, degree_vec(0.0, -59.0, 0.0), CATMULL),
                k(1.36, degree_vec(0.0, -59.0, 0.0), CATMULL),
                k(2.72, degree_vec(0.0, -50.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "top_gills",
            &[
                k(0.0, degree_vec(33.0, 0.0, 0.0), CATMULL),
                k(1.08, degree_vec(47.4, 0.0, 0.0), CATMULL),
                k(1.44, degree_vec(47.4, 0.0, 0.0), CATMULL),
                k(2.72, degree_vec(33.0, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};

pub static WALK_FLOOR_UNDERWATER: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.04,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, -5.0, 6.0), CATMULL),
                k(1.04, degree_vec(0.0, 5.0, -4.0), CATMULL),
                k(2.04, degree_vec(0.0, -5.0, 6.0), CATMULL),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 1.5, 0.0), CATMULL),
                k(2.04, pos_vec(0.0, 1.5, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(0.0, -15.0, -30.0), CATMULL),
                k(0.72, degree_vec(0.0, 9.0, -30.0), CATMULL),
                k(1.12, degree_vec(0.0, 13.0, -24.0), CATMULL),
                k(1.44, degree_vec(0.0, 9.0, -30.0), CATMULL),
                k(2.04, degree_vec(0.0, -15.0, -30.0), CATMULL),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.96, pos_vec(0.4, 0.0, 0.0), CATMULL),
                k(2.04, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(95.0, -20.0, 70.0), CATMULL),
                k(0.68, degree_vec(255.0, -20.0, 230.0), CATMULL),
                k(1.12, degree_vec(280.0, -25.0, 255.0), CATMULL),
                k(1.52, degree_vec(255.0, -20.0, 230.0), CATMULL),
                k(2.04, degree_vec(95.0, -20.0, 70.0), CATMULL),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.5, 0.0, 0.0), CATMULL),
                k(0.96, pos_vec(0.5, 0.0, 0.0), CATMULL),
                k(2.04, pos_vec(0.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-5.0, -20.0, 30.0), CATMULL),
                k(0.72, degree_vec(0.0, 10.0, 25.0), CATMULL),
                k(1.44, degree_vec(0.0, 10.0, 25.0), CATMULL),
                k(2.04, degree_vec(-5.0, -20.0, 30.0), CATMULL),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(-0.5, 0.0, 0.0), CATMULL),
                k(0.96, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(2.04, pos_vec(-0.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(5.0, 15.0, 25.0), CATMULL),
                k(0.72, degree_vec(-10.0, -20.0, 35.0), CATMULL),
                k(1.44, degree_vec(-10.0, -20.0, 35.0), CATMULL),
                k(2.04, degree_vec(5.0, 15.0, 25.0), CATMULL),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(-0.7, 0.0, 0.0), CATMULL),
                k(0.96, pos_vec(-0.4, 0.0, 0.0), CATMULL),
                k(2.04, pos_vec(-0.7, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(0.0, 16.5, 0.0), CATMULL),
                k(0.56, degree_vec(0.0, 1.12, 0.0), CATMULL),
                k(1.44, degree_vec(0.0, 17.5, 0.0), CATMULL),
                k(2.04, degree_vec(0.0, 16.5, 0.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 4.0, -5.8), CATMULL),
                k(1.04, degree_vec(0.0, -4.0, 5.0), CATMULL),
                k(2.04, degree_vec(0.0, 4.0, -5.8), CATMULL),
            ],
        ),
        rot(
            "left_gills",
            &[
                k(0.0, degree_vec(0.0, -60.0, 0.0), CATMULL),
                k(1.24, degree_vec(0.0, -45.0, 0.0), CATMULL),
                k(2.04, degree_vec(0.0, -60.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_gills",
            &[
                k(0.0, degree_vec(0.0, 38.0, 0.0), CATMULL),
                k(0.64, degree_vec(0.0, 53.0, 0.0), CATMULL),
                k(2.04, degree_vec(0.0, 38.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "top_gills",
            &[
                k(0.0, degree_vec(-34.0, 0.0, 0.0), CATMULL),
                k(1.04, degree_vec(-41.5, 0.0, 0.0), CATMULL),
                k(2.04, degree_vec(-34.0, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};

pub static BABY_AXOLOTL_PLAY_DEAD: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.04,
    looping: false,
    channels: &[
        rot("body", &[k(0.0, degree_vec(0.0, 0.0, 30.0), CATMULL)]),
        pos("body", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("body", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
        rot(
            "right_front_leg",
            &[k(0.0, degree_vec(202.35, -30.33, -40.82), CATMULL)],
        ),
        pos("right_front_leg", &[k(0.0, pos_vec(0.2, 0.0, 0.0), LINEAR)]),
        scale(
            "right_front_leg",
            &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)],
        ),
        rot(
            "right_hind_leg",
            &[k(0.0, degree_vec(418.0, -50.0, 35.8), CATMULL)],
        ),
        pos("right_hind_leg", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale(
            "right_hind_leg",
            &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)],
        ),
        rot(
            "left_front_leg",
            &[k(0.0, degree_vec(177.0, 22.76, 15.9), CATMULL)],
        ),
        pos("left_front_leg", &[k(0.0, pos_vec(-0.2, 0.0, 0.0), LINEAR)]),
        scale(
            "left_front_leg",
            &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)],
        ),
        rot(
            "left_hind_leg",
            &[k(0.0, degree_vec(16.4287, -37.6467, 16.9822), CATMULL)],
        ),
        pos("left_hind_leg", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("left_hind_leg", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
        rot("tail", &[k(0.0, degree_vec(0.0, -18.67, 0.0), LINEAR)]),
        pos("tail", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("tail", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
        rot("head", &[k(0.0, degree_vec(-4.21, -0.95, -6.33), LINEAR)]),
        pos("head", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("head", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
        rot(
            "left_gills",
            &[k(0.0, degree_vec(0.0, 43.21, 0.0), CATMULL)],
        ),
        pos("left_gills", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("left_gills", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
        rot(
            "right_gills",
            &[k(0.0, degree_vec(0.0, -55.87, 0.0), CATMULL)],
        ),
        pos("right_gills", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("right_gills", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
        rot("top_gills", &[k(0.0, degree_vec(43.0, 0.0, 0.0), CATMULL)]),
        pos("top_gills", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("top_gills", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
        rot("root", &[k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR)]),
        pos("root", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        scale("root", &[k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR)]),
    ],
};
