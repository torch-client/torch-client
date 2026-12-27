#![allow(clippy::excessive_precision)]

use crate::entities::keyframe::{AnimationDefinition, LINEAR, degree_vec, k, pos, pos_vec, rot};

pub static BAT_RESTING: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.5,
    looping: true,
    channels: &[
        rot("head", &[k(0.0, degree_vec(180.0, 0.0, 0.0), LINEAR)]),
        pos("head", &[k(0.0, pos_vec(0.0, 0.5, 0.0), LINEAR)]),
        rot("body", &[k(0.0, degree_vec(180.0, 0.0, 0.0), LINEAR)]),
        pos("body", &[k(0.0, pos_vec(0.0, 0.5, 0.0), LINEAR)]),
        rot("feet", &[k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR)]),
        rot("right_wing", &[k(0.0, degree_vec(0.0, -10.0, 0.0), LINEAR)]),
        pos("right_wing", &[k(0.0, pos_vec(0.0, 0.0, 1.0), LINEAR)]),
        rot(
            "right_wing_tip",
            &[k(0.0, degree_vec(0.0, -120.0, 0.0), LINEAR)],
        ),
        rot("left_wing", &[k(0.0, degree_vec(0.0, 10.0, 0.0), LINEAR)]),
        pos("left_wing", &[k(0.0, pos_vec(0.0, 0.0, 1.0), LINEAR)]),
        rot(
            "left_wing_tip",
            &[k(0.0, degree_vec(0.0, 120.0, 0.0), LINEAR)],
        ),
    ],
};

pub static BAT_FLYING: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.5,
    looping: true,
    channels: &[
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.125, degree_vec(20.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.125, pos_vec(0.0, 2.0, 0.0), LINEAR),
                k(0.25, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(0.375, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4583, pos_vec(0.0, -1.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "body",
            &[
                k(0.0, degree_vec(40.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(52.5, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(40.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.125, pos_vec(0.0, 2.0, 0.0), LINEAR),
                k(0.25, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(0.375, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4583, pos_vec(0.0, -1.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "feet",
            &[
                k(0.0, degree_vec(10.0, 0.0, 0.0), LINEAR),
                k(0.125, degree_vec(-21.25, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(-12.5, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(10.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_wing",
            &[
                k(0.0, degree_vec(0.0, 85.0, 0.0), LINEAR),
                k(0.125, degree_vec(0.0, -55.0, 0.0), LINEAR),
                k(0.25, degree_vec(0.0, 50.0, 0.0), LINEAR),
                k(0.375, degree_vec(0.0, 70.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 85.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_wing_tip",
            &[
                k(0.0, degree_vec(0.0, 10.5, 0.0), LINEAR),
                k(0.0417, degree_vec(0.0, 65.5, 0.0), LINEAR),
                k(0.2083, degree_vec(0.0, -135.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 10.5, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_wing",
            &[
                k(0.0, degree_vec(0.0, -85.0, 0.0), LINEAR),
                k(0.125, degree_vec(0.0, 55.0, 0.0), LINEAR),
                k(0.25, degree_vec(0.0, -50.0, 0.0), LINEAR),
                k(0.375, degree_vec(0.0, -70.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, -85.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_wing_tip",
            &[
                k(0.0, degree_vec(0.0, -10.5, 0.0), LINEAR),
                k(0.0417, degree_vec(0.0, -65.5, 0.0), LINEAR),
                k(0.2083, degree_vec(0.0, 135.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, -10.5, 0.0), LINEAR),
            ],
        ),
    ],
};
