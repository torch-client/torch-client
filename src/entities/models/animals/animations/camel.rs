#![allow(clippy::approx_constant, dead_code)]

use crate::entities::keyframe::{
    AnimationDefinition, CATMULL, LINEAR, degree_vec, k, pos, pos_vec, rot,
};

pub static CAMEL_WALK: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.5,
    looping: true,
    channels: &[
        rot(
            "root",
            &[
                k(0.0, degree_vec(0.0, 0.0, 2.5), CATMULL),
                k(1.0, degree_vec(0.0, 0.0, -2.5), CATMULL),
                k(1.5, degree_vec(0.0, 0.0, 2.5), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(2.5, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(-2.5, 0.0, 0.0), CATMULL),
                k(0.75, degree_vec(2.5, 0.0, 0.0), CATMULL),
                k(1.125, degree_vec(-2.5, 0.0, 0.0), CATMULL),
                k(1.5, degree_vec(2.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(22.5, 0.0, 0.0), CATMULL),
                k(0.75, degree_vec(-22.5, 0.0, 0.0), CATMULL),
                k(1.5, degree_vec(22.5, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.4583, pos_vec(0.0, 4.0, 0.0), CATMULL),
                k(0.75, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.5, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-22.5, 0.0, 0.0), CATMULL),
                k(0.75, degree_vec(22.5, 0.0, 0.0), CATMULL),
                k(1.5, degree_vec(-22.5, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.75, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.2083, pos_vec(0.0, 4.0, 0.0), CATMULL),
                k(1.5, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(-20.4, 0.0, 0.0), CATMULL),
                k(0.75, degree_vec(22.5, 0.0, 0.0), CATMULL),
                k(1.375, degree_vec(-22.5, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(-20.4, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(0.0, -0.21, 0.0), CATMULL),
                k(0.75, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.0833, pos_vec(0.0, 4.0, 0.0), CATMULL),
                k(1.375, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5, pos_vec(0.0, -0.21, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(22.5, 0.0, 0.0), CATMULL),
                k(0.625, degree_vec(-22.5, 0.0, 0.0), CATMULL),
                k(1.5, degree_vec(22.5, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.375, pos_vec(0.0, 4.0, 0.0), CATMULL),
                k(0.625, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.5, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(0.0, 0.0, -22.5), CATMULL),
                k(0.75, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.125, degree_vec(0.0, 0.0, -22.5), CATMULL),
                k(1.5, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(0.0, 0.0, 22.5), CATMULL),
                k(0.75, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.125, degree_vec(0.0, 0.0, 22.5), CATMULL),
                k(1.5, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(15.94102, -8.42106, 20.94102), CATMULL),
                k(0.75, degree_vec(15.94102, 8.42106, -20.94102), CATMULL),
                k(1.5, degree_vec(15.94102, -8.42106, 20.94102), CATMULL),
            ],
        ),
    ],
};

pub static CAMEL_SIT: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.0,
    looping: false,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3, degree_vec(30.0, 0.0, 0.0), LINEAR),
                k(1.8, degree_vec(24.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3, pos_vec(0.0, 0.0, 1.0), LINEAR),
                k(1.8, pos_vec(0.0, -6.0, 1.0), LINEAR),
                k(2.0, pos_vec(0.0, -19.9, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(-30.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(-30.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(-90.0, 10.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, pos_vec(0.0, -2.0, 11.0), LINEAR),
                k(1.5, pos_vec(0.0, -2.0, 11.0), LINEAR),
                k(1.7, pos_vec(0.0, -8.4, 11.4), LINEAR),
                k(2.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(-30.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(-30.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(-90.0, -10.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, pos_vec(0.0, -2.0, 11.0), LINEAR),
                k(1.5, pos_vec(0.0, -2.0, 11.0), LINEAR),
                k(1.7, pos_vec(0.0, -8.4, 11.4), LINEAR),
                k(2.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(1.7, degree_vec(-15.0, -3.0, 0.0), LINEAR),
                k(1.9, degree_vec(-65.0, -9.0, 0.0), LINEAR),
                k(2.0, degree_vec(-90.0, -15.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5, pos_vec(0.0, 0.0, 1.0), LINEAR),
                k(1.7, pos_vec(1.0, -0.62, 0.25), LINEAR),
                k(1.9, pos_vec(0.5, -11.25, 2.5), LINEAR),
                k(2.0, pos_vec(1.0, -20.5, 5.0), LINEAR),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(1.7, degree_vec(-15.0, 3.0, 0.0), LINEAR),
                k(1.9, degree_vec(-65.0, 9.0, 0.0), LINEAR),
                k(2.0, degree_vec(-90.0, 15.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5, pos_vec(0.0, 0.0, 1.0), LINEAR),
                k(1.7, pos_vec(-1.0, -0.62, 0.25), LINEAR),
                k(1.9, pos_vec(-0.5, -11.25, 2.5), LINEAR),
                k(2.0, pos_vec(-1.0, -20.5, 5.0), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.7, degree_vec(-27.5, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(-21.25, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(5.0, 0.0, 0.0), LINEAR),
                k(1.7, degree_vec(5.0, 0.0, 0.0), LINEAR),
                k(1.9, degree_vec(80.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(50.0, 0.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static CAMEL_SIT_POSE: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.0,
    looping: false,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, -19.9, 0.0), LINEAR),
                k(1.0, pos_vec(0.0, -19.9, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(-90.0, 10.0, 0.0), LINEAR),
                k(1.0, degree_vec(-90.0, 10.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
                k(1.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-90.0, -10.0, 0.0), LINEAR),
                k(1.0, degree_vec(-90.0, -10.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
                k(1.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(-90.0, -15.0, 0.0), LINEAR),
                k(1.0, degree_vec(-90.0, -15.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(1.0, -20.5, 5.0), LINEAR),
                k(1.0, pos_vec(1.0, -20.5, 5.0), LINEAR),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(-90.0, 15.0, 0.0), LINEAR),
                k(1.0, degree_vec(-90.0, 15.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(-1.0, -20.5, 5.0), LINEAR),
                k(1.0, pos_vec(-1.0, -20.5, 5.0), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(50.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(50.0, 0.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static CAMEL_STANDUP: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.6,
    looping: false,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.7, degree_vec(-17.5, 0.0, 0.0), CATMULL),
                k(1.8, degree_vec(-17.83, 0.0, 0.0), CATMULL),
                k(2.3, degree_vec(-5.83, 0.0, 0.0), LINEAR),
                k(2.6, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, -19.9, 0.0), LINEAR),
                k(0.7, pos_vec(0.0, -19.9, -3.0), LINEAR),
                k(1.4, pos_vec(0.0, -12.76, -4.0), CATMULL),
                k(1.8, pos_vec(0.0, -10.1, -4.0), CATMULL),
                k(2.3, pos_vec(0.0, -2.9, -2.0), LINEAR),
                k(2.6, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(-90.0, 10.0, 0.0), LINEAR),
                k(0.5, degree_vec(-90.0, 10.0, 0.0), LINEAR),
                k(1.1, degree_vec(-49.06, 10.0, 0.0), LINEAR),
                k(1.8, degree_vec(-22.5, 10.0, 0.0), LINEAR),
                k(2.3, degree_vec(-25.0, 10.0, 0.0), LINEAR),
                k(2.6, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
                k(0.5, pos_vec(0.0, -20.6, 8.0), LINEAR),
                k(1.1, pos_vec(0.0, -7.14, 4.42), LINEAR),
                k(1.8, pos_vec(0.0, -1.27, -1.33), LINEAR),
                k(2.3, pos_vec(0.0, -1.27, -0.33), LINEAR),
                k(2.6, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-90.0, -10.0, 0.0), LINEAR),
                k(0.5, degree_vec(-90.0, -10.0, 0.0), LINEAR),
                k(1.1, degree_vec(-49.06, -10.0, 0.0), LINEAR),
                k(1.8, degree_vec(-22.5, -10.0, 0.0), LINEAR),
                k(2.3, degree_vec(-25.0, -10.0, 0.0), LINEAR),
                k(2.6, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(0.0, -20.6, 12.0), LINEAR),
                k(0.5, pos_vec(0.0, -20.6, 8.0), LINEAR),
                k(1.1, pos_vec(0.0, -7.14, 4.42), LINEAR),
                k(1.8, pos_vec(0.0, -1.27, -1.33), LINEAR),
                k(2.3, pos_vec(0.0, -1.27, -0.33), LINEAR),
                k(2.6, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(-90.0, -15.0, 0.0), LINEAR),
                k(0.3, degree_vec(-90.0, 0.0, 0.0), LINEAR),
                k(0.6, degree_vec(-90.0, 0.0, 0.0), LINEAR),
                k(1.1, degree_vec(-60.0, 0.0, 0.0), LINEAR),
                k(1.9, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(2.2, degree_vec(30.0, 0.0, 0.0), LINEAR),
                k(2.6, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(1.0, -20.5, 5.0), LINEAR),
                k(0.3, pos_vec(-2.0, -20.5, 3.0), LINEAR),
                k(0.6, pos_vec(-2.0, -20.5, 3.0), LINEAR),
                k(1.1, pos_vec(-2.0, -10.5, 2.0), LINEAR),
                k(1.5, pos_vec(-2.0, -0.4, -3.9), LINEAR),
                k(1.9, pos_vec(-2.0, -4.3, -9.8), LINEAR),
                k(2.2, pos_vec(-1.0, -2.5, -5.0), LINEAR),
                k(2.6, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(-90.0, 15.0, 0.0), LINEAR),
                k(0.3, degree_vec(-90.0, 0.0, 0.0), LINEAR),
                k(0.6, degree_vec(-90.0, 0.0, 0.0), LINEAR),
                k(1.1, degree_vec(-60.0, 0.0, 0.0), LINEAR),
                k(1.9, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(2.2, degree_vec(30.0, 0.0, 0.0), LINEAR),
                k(2.6, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(-1.0, -20.5, 5.0), LINEAR),
                k(0.3, pos_vec(2.0, -20.5, 3.0), LINEAR),
                k(0.6, pos_vec(2.0, -20.5, 3.0), LINEAR),
                k(1.1, pos_vec(2.0, -10.5, 2.0), LINEAR),
                k(1.5, pos_vec(2.0, -0.4, -3.9), LINEAR),
                k(1.9, pos_vec(2.0, -4.3, -9.8), LINEAR),
                k(2.2, pos_vec(1.0, -2.5, -5.0), LINEAR),
                k(2.6, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.3, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.8, degree_vec(55.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(65.0, 0.0, 0.0), LINEAR),
                k(2.4, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(50.0, 0.0, 0.0), LINEAR),
                k(0.4, degree_vec(55.0, 0.0, 0.0), LINEAR),
                k(0.9, degree_vec(55.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(17.5, 0.0, 0.0), LINEAR),
                k(2.6, degree_vec(5.0, 0.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static CAMEL_DASH: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.5,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(5.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(5.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "tail",
            &[
                k(0.0, degree_vec(67.5, 0.0, 0.0), CATMULL),
                k(0.125, degree_vec(112.5, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(67.5, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(112.5, 0.0, 0.0), CATMULL),
                k(0.5, degree_vec(67.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(10.0, 0.0, 0.0), CATMULL),
                k(0.125, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(10.0, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.5, degree_vec(10.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(44.97272, 1.76749, -1.76833), CATMULL),
                k(0.125, degree_vec(-90.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(44.97272, 1.76749, -1.76833), CATMULL),
                k(0.375, degree_vec(-90.0, 0.0, 0.0), CATMULL),
                k(0.5, degree_vec(44.97272, 1.76749, -1.76833), CATMULL),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-90.0, 0.0, 0.0), CATMULL),
                k(0.125, degree_vec(44.97272, -1.76749, 1.76833), CATMULL),
                k(0.25, degree_vec(-90.0, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(44.97272, -1.76749, 1.76833), CATMULL),
                k(0.5, degree_vec(-90.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.125, degree_vec(-45.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(-45.0, 0.0, 0.0), CATMULL),
                k(0.5, degree_vec(90.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(-45.0, 0.0, 0.0), CATMULL),
                k(0.125, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(-45.0, 0.0, 0.0), CATMULL),
                k(0.375, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.5, degree_vec(-45.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(0.0, degree_vec(0.0, -67.5, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, -67.5, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(0.0, degree_vec(0.0, 67.5, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 67.5, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static CAMEL_IDLE: AnimationDefinition = AnimationDefinition {
    length_seconds: 4.0,
    looping: false,
    channels: &[
        rot(
            "tail",
            &[
                k(0.0, degree_vec(5.0, 0.0, 0.0), CATMULL),
                k(1.0, degree_vec(4.98107, 0.43523, -4.98107), CATMULL),
                k(3.0, degree_vec(4.9872, -0.29424, 3.36745), CATMULL),
                k(4.0, degree_vec(5.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(2.0, degree_vec(-2.5, 0.0, 0.0), CATMULL),
                k(4.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(2.5, degree_vec(0.0, 0.0, -45.0), CATMULL),
                k(2.625, degree_vec(0.0, 0.0, 22.5), CATMULL),
                k(2.75, degree_vec(0.0, 0.0, -45.0), CATMULL),
                k(2.875, degree_vec(0.0, 0.0, 22.5), CATMULL),
                k(3.0, degree_vec(0.0, 0.0, -45.0), CATMULL),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(2.5, degree_vec(0.0, 0.0, 45.0), CATMULL),
                k(2.625, degree_vec(0.0, 0.0, -22.5), CATMULL),
                k(2.75, degree_vec(0.0, 0.0, 45.0), CATMULL),
                k(2.875, degree_vec(0.0, 0.0, -22.5), CATMULL),
                k(3.0, degree_vec(0.0, 0.0, 45.0), CATMULL),
            ],
        ),
    ],
};
