#![allow(clippy::approx_constant, dead_code)]

use crate::entities::keyframe::{
    AnimationDefinition, CATMULL, LINEAR, degree_vec, k, pos, pos_vec, rot, scale, scale_vec,
};

pub static BABY_TRANSFORM: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.0,
    looping: false,
    channels: &[
        scale(
            "head",
            &[k(
                0.0,
                scale_vec(1.2000000476837158, 1.2000000476837158, 1.2000000476837158),
                LINEAR,
            )],
        ),
        pos("head", &[k(0.0, pos_vec(0.0, 1.0, 1.0), LINEAR)]),
    ],
};

pub static SNIFFER_SNIFFSNIFF: AnimationDefinition = AnimationDefinition {
    length_seconds: 8.0,
    looping: true,
    channels: &[scale(
        "nose",
        &[
            k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
            k(0.5417, scale_vec(1.0, 1.0, 1.0), LINEAR),
            k(0.5833, scale_vec(1.0, 0.5, 1.0), CATMULL),
            k(0.6667, scale_vec(1.0, 2.5, 1.0), CATMULL),
            k(0.7917, scale_vec(1.0, 1.0, 1.0), CATMULL),
            k(0.9167, scale_vec(1.0, 1.0, 1.0), CATMULL),
            k(1.0, scale_vec(1.0, 3.0, 1.0), CATMULL),
            k(1.125, scale_vec(1.0, 1.0, 1.0), LINEAR),
            k(2.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
        ],
    )],
};

pub static SNIFFER_LONGSNIFF: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.0,
    looping: false,
    channels: &[
        scale(
            "nose",
            &[
                k(0.0, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(0.0833, scale_vec(1.0, 0.699999988079071, 1.0), CATMULL),
                k(0.125, scale_vec(1.0, 3.0, 1.0), CATMULL),
                k(0.25, scale_vec(1.0, 3.0, 1.0), CATMULL),
                k(0.7083, scale_vec(1.0, 4.0, 1.0), CATMULL),
                k(0.8333, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(1.0, scale_vec(1.0, 1.0, 1.0), CATMULL),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.125, degree_vec(-5.0, 0.0, 0.0), LINEAR),
                k(0.875, degree_vec(-20.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static SNIFFER_WALK: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.0,
    looping: true,
    channels: &[
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(0.75, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.1667, pos_vec(0.0, 0.0, -1.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, 3.0), LINEAR),
            ],
        ),
        rot(
            "right_mid_leg",
            &[
                k(0.0, degree_vec(-7.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.3333, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.75, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(-7.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_mid_leg",
            &[
                k(0.0, pos_vec(0.0, 2.67, -0.67), LINEAR),
                k(0.1667, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.3333, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(1.1667, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(1.9167, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(2.0, pos_vec(0.0, 2.67, -0.67), LINEAR),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(25.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(1.5833, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(1.75, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, -0.5), LINEAR),
                k(0.5833, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(1.0, pos_vec(0.0, 2.22, 0.78), LINEAR),
                k(1.3333, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(1.5833, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.75, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, -0.5), LINEAR),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5833, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(-35.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, pos_vec(0.0, 0.0, -1.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(1.75, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_mid_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(1.3333, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_mid_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(0.1667, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(0.9167, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(1.1667, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, 2.0), LINEAR),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(25.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5833, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(25.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 2.22, 0.78), LINEAR),
                k(0.3333, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(0.5833, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.75, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, -0.5), LINEAR),
                k(1.5833, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(2.0, pos_vec(0.0, 2.22, 0.78), LINEAR),
            ],
        ),
        rot(
            "body",
            &[
                k(0.0, degree_vec(1.0, 0.0, -2.5), LINEAR),
                k(0.5, degree_vec(-1.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(1.0, 0.0, 2.5), LINEAR),
                k(1.5, degree_vec(-1.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(1.0, 0.0, -2.5), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.2083, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.375, pos_vec(0.0, -1.0, 0.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.2083, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.375, pos_vec(0.0, -1.0, 0.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(7.5, 0.0, 0.0), CATMULL),
                k(0.1667, degree_vec(9.0, 0.0, 0.0), CATMULL),
                k(0.875, degree_vec(-1.0, 0.0, 0.0), CATMULL),
                k(1.25, degree_vec(7.0, 0.0, 0.0), CATMULL),
                k(1.75, degree_vec(5.0, 0.0, 0.0), CATMULL),
                k(2.0, degree_vec(7.5, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, -2.5), CATMULL),
                k(0.5, degree_vec(0.0, 0.0, -7.5), CATMULL),
                k(1.0, degree_vec(0.0, 0.0, -2.5), CATMULL),
                k(1.5, degree_vec(0.0, 0.0, -7.5), CATMULL),
                k(2.0, degree_vec(0.0, 0.0, -2.5), CATMULL),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, 2.5), CATMULL),
                k(0.5, degree_vec(0.0, 0.0, 7.5), CATMULL),
                k(1.0, degree_vec(0.0, 0.0, 2.5), CATMULL),
                k(1.5, degree_vec(0.0, 0.0, 7.5), CATMULL),
                k(2.0, degree_vec(0.0, 0.0, 2.5), CATMULL),
            ],
        ),
    ],
};

pub static SNIFFER_SNIFF_SEARCH: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.0,
    looping: true,
    channels: &[
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(0.75, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.1667, pos_vec(0.0, 0.0, -1.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, 3.0), LINEAR),
            ],
        ),
        rot(
            "right_mid_leg",
            &[
                k(0.0, degree_vec(-7.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.3333, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.75, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(-7.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_mid_leg",
            &[
                k(0.0, pos_vec(0.0, 2.67, -0.67), LINEAR),
                k(0.1667, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.3333, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(1.1667, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(1.9167, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(2.0, pos_vec(0.0, 2.67, -0.67), LINEAR),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(25.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(1.5833, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(1.75, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, -0.5), LINEAR),
                k(0.5833, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(1.0, pos_vec(0.0, 2.22, 0.78), LINEAR),
                k(1.3333, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(1.5833, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.75, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, -0.5), LINEAR),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5833, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(-35.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, pos_vec(0.0, 0.0, -1.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(1.75, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_mid_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(1.1667, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(1.3333, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_mid_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(0.1667, pos_vec(0.0, 0.0, 3.0), LINEAR),
                k(0.9167, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(1.1667, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(2.0, pos_vec(0.0, 0.0, 2.0), LINEAR),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(25.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5833, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(25.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 2.22, 0.78), LINEAR),
                k(0.3333, pos_vec(0.0, 4.0, -1.0), LINEAR),
                k(0.5833, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.75, pos_vec(0.0, 0.0, -2.0), LINEAR),
                k(1.0, pos_vec(0.0, 0.0, -0.5), LINEAR),
                k(1.5833, pos_vec(0.0, 0.0, 2.0), LINEAR),
                k(2.0, pos_vec(0.0, 2.22, 0.78), LINEAR),
            ],
        ),
        rot(
            "body",
            &[
                k(0.0, degree_vec(2.5, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(1.25, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(2.5, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(0.125, degree_vec(33.61503, 11.46526, 9.803), LINEAR),
                k(0.875, degree_vec(34.71128, 17.67415, 14.15251), LINEAR),
                k(1.125, degree_vec(37.21128, -17.67415, -14.15251), LINEAR),
                k(1.875, degree_vec(38.30529, -21.62827, -17.40292), LINEAR),
                k(2.0, degree_vec(35.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, pos_vec(0.0, -2.0, 0.0), LINEAR),
                k(2.0, pos_vec(0.0, -2.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, -2.5), LINEAR),
                k(0.25, degree_vec(0.0, 0.0, -15.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, -2.5), LINEAR),
                k(0.75, degree_vec(0.0, 0.0, -15.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, -2.5), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, -15.0), LINEAR),
                k(1.5, degree_vec(0.0, 0.0, -2.5), LINEAR),
                k(1.75, degree_vec(0.0, 0.0, -15.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, -2.5), LINEAR),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, 2.5), LINEAR),
                k(0.25, degree_vec(0.0, 0.0, 15.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 2.5), LINEAR),
                k(0.75, degree_vec(0.0, 0.0, 15.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 2.5), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, 15.0), LINEAR),
                k(1.5, degree_vec(0.0, 0.0, 2.5), LINEAR),
                k(1.75, degree_vec(0.0, 0.0, 15.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 2.5), LINEAR),
            ],
        ),
        scale(
            "nose",
            &[
                k(0.0, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(0.0833, scale_vec(1.0, 1.5, 1.0), CATMULL),
                k(0.2083, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(0.375, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(0.4583, scale_vec(1.0, 2.5, 1.0), CATMULL),
                k(0.625, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(0.8333, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(0.9167, scale_vec(1.0, 2.5, 1.0), CATMULL),
                k(1.0833, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(1.2917, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(1.3333, scale_vec(1.0, 2.5, 1.0), CATMULL),
                k(1.5, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(1.625, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(1.6667, scale_vec(1.0, 3.5, 1.0), CATMULL),
                k(1.8333, scale_vec(1.0, 1.0, 1.0), CATMULL),
                k(2.0, scale_vec(1.0, 1.0, 1.0), CATMULL),
            ],
        ),
    ],
};

pub static SNIFFER_DIG: AnimationDefinition = AnimationDefinition {
    length_seconds: 8.0,
    looping: false,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(1.5, 0.0, 0.0), LINEAR),
                k(1.3333, degree_vec(-5.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.5, degree_vec(2.5, 0.0, 0.0), LINEAR),
                k(3.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(3.5, degree_vec(2.5, 0.0, 0.0), LINEAR),
                k(4.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(4.5, degree_vec(2.5, 0.0, 0.0), LINEAR),
                k(5.6667, degree_vec(5.0, 0.0, 0.0), LINEAR),
                k(5.8333, degree_vec(-2.5, 0.0, 0.0), LINEAR),
                k(6.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(1.5, pos_vec(0.0, -7.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "body",
            &[
                k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(1.5, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(
                    1.5417,
                    scale_vec(1.0399999618530273, 0.9800000190734863, 1.0199999809265137),
                    LINEAR,
                ),
                k(1.5833, scale_vec(1.0, 1.0, 1.0), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.1667, degree_vec(10.0, 0.0, 0.0), CATMULL),
                k(1.4167, degree_vec(-10.0, 0.0, 0.0), CATMULL),
                k(1.5, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.5833, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.875, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(2.0833, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(2.5, degree_vec(47.5, 0.0, 0.0), CATMULL),
                k(2.6667, degree_vec(38.44, 0.0, 0.0), CATMULL),
                k(2.875, degree_vec(10.95951, 13.57454, -14.93501), CATMULL),
                k(3.2083, degree_vec(47.5, 0.0, 0.0), CATMULL),
                k(3.5833, degree_vec(55.0, 0.0, 0.0), CATMULL),
                k(3.7917, degree_vec(4.2932, -16.187, 10.90042), CATMULL),
                k(4.125, degree_vec(47.5, 0.0, 0.0), CATMULL),
                k(4.4167, degree_vec(54.71135, 7.98009, -5.56662), CATMULL),
                k(4.5, degree_vec(55.72895, -6.77684, 4.46197), CATMULL),
                k(4.5833, degree_vec(54.71135, 7.98009, -5.56662), CATMULL),
                k(4.6667, degree_vec(55.72895, -6.77684, 4.46197), CATMULL),
                k(4.75, degree_vec(54.71135, 7.98009, -5.56662), CATMULL),
                k(4.8333, degree_vec(55.72895, -6.77684, 4.46197), CATMULL),
                k(5.0, degree_vec(65.0, 0.0, 0.0), CATMULL),
                k(5.75, degree_vec(65.0, 0.0, 0.0), CATMULL),
                k(5.9167, degree_vec(-32.5, 0.0, 0.0), CATMULL),
                k(6.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.625, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.375, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(1.5, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(1.5833, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(1.875, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(2.0833, pos_vec(0.0, 3.0, 0.0), LINEAR),
                k(2.2917, pos_vec(0.0, 6.0, 0.0), LINEAR),
                k(2.6667, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(3.2083, pos_vec(0.0, 4.0, 0.0), LINEAR),
                k(3.5833, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(4.125, pos_vec(0.0, 4.0, 0.0), LINEAR),
                k(5.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(5.75, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(6.0, pos_vec(0.0, 1.5, 0.0), LINEAR),
                k(6.25, pos_vec(0.0, 1.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, -2.5), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, -2.5), LINEAR),
                k(1.4167, degree_vec(0.0, 0.0, -50.0), LINEAR),
                k(1.5833, degree_vec(0.0, 0.0, -30.0), LINEAR),
                k(5.9167, degree_vec(0.0, 0.0, -30.0), LINEAR),
                k(6.0833, degree_vec(0.0, 0.0, -65.0), LINEAR),
                k(6.3333, degree_vec(0.0, 0.0, -30.0), LINEAR),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, 2.5), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, 2.5), LINEAR),
                k(1.4167, degree_vec(0.0, 0.0, 50.0), LINEAR),
                k(1.5833, degree_vec(0.0, 0.0, 30.0), LINEAR),
                k(5.9167, degree_vec(0.0, 0.0, 30.0), LINEAR),
                k(6.0833, degree_vec(0.0, 0.0, 65.0), LINEAR),
                k(6.3333, degree_vec(0.0, 0.0, 30.0), LINEAR),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.2083, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.375, degree_vec(0.0, 0.0, 90.0), LINEAR),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.2083, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.2917, pos_vec(-2.0, -0.75, 0.0), LINEAR),
                k(1.375, pos_vec(-4.0, -5.5, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_mid_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.4167, degree_vec(0.0, 0.0, 90.0), LINEAR),
            ],
        ),
        pos(
            "right_mid_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.25, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, pos_vec(-2.0, -0.75, 0.0), LINEAR),
                k(1.4167, pos_vec(-4.0, -5.5, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(0.0, 0.0, 90.0), LINEAR),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.4167, pos_vec(-2.0, -0.75, 0.0), LINEAR),
                k(1.5, pos_vec(-4.0, -5.5, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.2083, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.375, degree_vec(0.0, 0.0, -90.0), LINEAR),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.2083, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.2917, pos_vec(2.0, -0.75, 0.0), LINEAR),
                k(1.375, pos_vec(4.0, -5.5, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_mid_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.4167, degree_vec(0.0, 0.0, -90.0), LINEAR),
            ],
        ),
        pos(
            "left_mid_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.25, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, pos_vec(2.0, -0.75, 0.0), LINEAR),
                k(1.4167, pos_vec(4.0, -5.5, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(0.0, 0.0, -90.0), LINEAR),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.3333, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.4167, pos_vec(2.0, -0.75, 0.0), LINEAR),
                k(1.5, pos_vec(4.0, -5.5, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static SNIFFER_STAND_UP: AnimationDefinition = AnimationDefinition {
    length_seconds: 3.0,
    looping: false,
    channels: &[
        rot(
            "body",
            &[
                k(0.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(2.5, 0.0, 0.0), LINEAR),
                k(1.5, degree_vec(-2.5, 0.0, 0.0), LINEAR),
                k(1.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.25, pos_vec(0.0, -7.0, 0.0), LINEAR),
                k(0.75, pos_vec(0.0, -7.0, 0.0), LINEAR),
                k(1.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.7083, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.3333, degree_vec(-5.0, 0.0, 0.0), LINEAR),
                k(0.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(10.0, 0.0, 0.0), LINEAR),
                k(1.375, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(1.375, pos_vec(0.0, 1.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, -30.0), LINEAR),
                k(0.9167, degree_vec(0.0, 0.0, -30.0), LINEAR),
                k(1.2083, degree_vec(0.0, 0.0, -5.0), LINEAR),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(0.0, degree_vec(0.0, 0.0, 30.0), LINEAR),
                k(0.9167, degree_vec(0.0, 0.0, 30.0), LINEAR),
                k(1.2083, degree_vec(0.0, 0.0, 5.0), LINEAR),
            ],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 90.0), CATMULL),
                k(0.4583, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_front_leg",
            &[
                k(0.0, pos_vec(-4.0, -5.5, 0.0), CATMULL),
                k(0.2083, pos_vec(6.0, -5.5, 0.0), CATMULL),
                k(0.4583, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_mid_leg",
            &[
                k(0.0833, degree_vec(0.0, 0.0, 90.0), CATMULL),
                k(0.5833, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_mid_leg",
            &[
                k(0.0833, pos_vec(-4.0, -5.5, 0.0), CATMULL),
                k(0.3333, pos_vec(6.0, -5.5, 0.0), CATMULL),
                k(0.5833, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_hind_leg",
            &[
                k(0.1667, degree_vec(0.0, 0.0, 90.0), CATMULL),
                k(0.6667, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.1667, pos_vec(-4.0, -5.5, 0.0), CATMULL),
                k(0.4167, pos_vec(6.0, -5.5, 0.0), CATMULL),
                k(0.6667, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, -90.0), CATMULL),
                k(0.4583, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_front_leg",
            &[
                k(0.0, pos_vec(4.0, -5.5, 0.0), CATMULL),
                k(0.2083, pos_vec(-6.0, -5.5, 0.0), CATMULL),
                k(0.4583, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_mid_leg",
            &[
                k(0.0833, degree_vec(0.0, 0.0, -90.0), CATMULL),
                k(0.5833, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_mid_leg",
            &[
                k(0.0833, pos_vec(4.0, -5.5, 0.0), CATMULL),
                k(0.3333, pos_vec(-6.0, -5.5, 0.0), CATMULL),
                k(0.5833, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.1667, degree_vec(0.0, 0.0, -90.0), CATMULL),
                k(0.6667, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.1667, pos_vec(4.0, -5.5, 0.0), CATMULL),
                k(0.4167, pos_vec(-6.0, -5.5, 0.0), CATMULL),
                k(0.6667, pos_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};

pub static SNIFFER_HAPPY: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.0,
    looping: true,
    channels: &[
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(-32.00206, 19.3546, -11.70092), CATMULL),
                k(1.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.5, degree_vec(-32.00206, -19.3546, 11.70092), CATMULL),
                k(2.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_ear",
            &[
                k(0.5, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.75, degree_vec(0.0, 0.0, -67.5), CATMULL),
                k(0.9583, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.125, degree_vec(0.0, 0.0, -67.5), CATMULL),
                k(1.2917, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_ear",
            &[
                k(0.5, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.75, degree_vec(0.0, 0.0, 67.5), CATMULL),
                k(0.9583, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.125, degree_vec(0.0, 0.0, 67.5), CATMULL),
                k(1.2917, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
    ],
};
