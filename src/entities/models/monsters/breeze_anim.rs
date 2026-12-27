#![allow(dead_code)]
#![allow(clippy::approx_constant, clippy::eq_op, clippy::excessive_precision)]

use crate::entities::keyframe::{
    AnimationDefinition, CATMULL, LINEAR, degree_vec, k, pos, rot, scale,
};

pub static IDLE: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.0,
    looping: true,
    channels: &[
        pos(
            "wind_top",
            &[
                k(0.0, [0.5, 0.0, 0.0], LINEAR),
                k(0.25, [0.5, 0.0, -0.5], LINEAR),
                k(0.75, [-0.5, 0.0, -0.5], LINEAR),
                k(1.25, [-0.5, 0.0, 0.5], LINEAR),
                k(1.75, [0.5, 0.0, 0.5], LINEAR),
                k(2.0, [0.5, 0.0, 0.0], LINEAR),
            ],
        ),
        pos(
            "wind_mid",
            &[
                k(0.0, [0.5, 0.0, -0.5], LINEAR),
                k(0.5, [-0.5, 0.0, -0.5], LINEAR),
                k(1.0, [-0.5, 0.0, 0.5], LINEAR),
                k(1.5, [0.5, 0.0, 0.5], LINEAR),
                k(2.0, [0.5, 0.0, -0.5], LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, [0.0, 0.0, 0.0], CATMULL),
                k(1.0, [0.0, -1.0, 0.0], CATMULL),
                k(2.0, [0.0, 0.0, 0.0], CATMULL),
            ],
        ),
        rot(
            "rods",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(2.0, degree_vec(0.0, 1080.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "rods",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(1.0, [0.0, 1.0, 0.0], LINEAR),
                k(2.0, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
    ],
};

pub static SHOOT: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.125,
    looping: false,
    channels: &[
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(-12.5, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(-12.5, 0.0, 0.0), LINEAR),
                k(0.9167, degree_vec(5.0, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.25, [0.0, 2.0, 0.0], LINEAR),
                k(0.7917, [0.0, 1.0, 2.0], LINEAR),
                k(0.9583, [0.0, 1.0, 0.0], LINEAR),
                k(1.125, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot("wind_bottom", &[k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR)]),
        rot(
            "wind_mid",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(12.5, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(12.5, 0.0, 0.0), LINEAR),
                k(0.9167, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "wind_mid",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.25, [0.0, 0.0, 5.0], LINEAR),
                k(0.75, [0.0, 0.0, 6.0], LINEAR),
                k(0.9167, [0.0, 0.0, -2.0], LINEAR),
                k(1.125, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "wind_top",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(15.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(15.0, 0.0, 0.0), LINEAR),
                k(0.9167, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "wind_top",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.25, [0.0, 0.0, 3.0], LINEAR),
                k(0.8333, [0.0, 0.0, 4.0], LINEAR),
                k(0.9583, [0.0, 0.0, -2.0], LINEAR),
                k(1.125, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(12.5, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(12.5, 0.0, 0.0), LINEAR),
                k(0.9167, degree_vec(-2.5, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.25, [0.0, -3.0, 5.0], LINEAR),
                k(0.8333, [0.0, -3.0, 6.0], LINEAR),
                k(0.9583, [0.0, -3.0, -1.0], LINEAR),
                k(1.125, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "rods",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 360.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static JUMP: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.5,
    looping: false,
    channels: &[
        pos(
            "body",
            &[
                k(0.0, [0.0, 10.0, 0.0], LINEAR),
                k(0.125, [0.0, -11.0, 0.0], LINEAR),
                k(0.5, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(22.5, 0.0, 0.0), LINEAR),
                k(0.2083, degree_vec(-19.25, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "wind_body",
            &[
                k(0.0, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(
                    0.125,
                    [1.0 - 1.0, 1.2999999523162842 - 1.0, 1.0 - 1.0],
                    LINEAR,
                ),
                k(0.5, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
            ],
        ),
        rot(
            "wind_bottom",
            &[
                k(0.0, degree_vec(0.0, 90.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 360.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "wind_bottom",
            &[
                k(0.0, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(
                    0.125,
                    [1.0 - 1.0, 1.100000023841858 - 1.0, 1.0 - 1.0],
                    LINEAR,
                ),
                k(0.5, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
            ],
        ),
        rot(
            "wind_mid",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 180.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "wind_mid",
            &[
                k(0.0, [0.0, 6.0, 0.0], LINEAR),
                k(0.125, [0.0, -2.0, 0.0], LINEAR),
                k(0.5, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "wind_top",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 90.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "wind_top",
            &[
                k(0.0, [0.0, 5.0, 0.0], LINEAR),
                k(0.125, [0.0, -2.0, 0.0], LINEAR),
                k(0.5, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "rods",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 360.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static INHALE: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.0,
    looping: false,
    channels: &[
        pos(
            "body",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.5, [0.0, 10.0, 0.0], LINEAR),
                k(0.625, [0.0, 10.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(22.5, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(22.5, 0.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "wind_body",
            &[
                k(0.0, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(0.5, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(0.625, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
            ],
        ),
        rot(
            "wind_bottom",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 90.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "wind_bottom",
            &[
                k(0.0, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(0.5, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(0.625, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
            ],
        ),
        rot(
            "wind_mid",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "wind_mid",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.5, [0.0, 6.0, 0.0], LINEAR),
                k(0.625, [0.0, 6.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "wind_top",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "wind_top",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.5, [0.0, 5.0, 0.0], LINEAR),
                k(0.625, [0.0, 5.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "rods",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 360.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static SLIDE: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.2,
    looping: false,
    channels: &[
        pos(
            "body",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.2, [0.0, 0.0, -6.0], LINEAR),
            ],
        ),
        pos(
            "wind_mid",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.2, [0.0, 0.0, -3.0], LINEAR),
            ],
        ),
        pos(
            "wind_top",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.2, [0.0, 0.0, -2.0], LINEAR),
            ],
        ),
    ],
};

pub static SLIDE_BACK: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.1,
    looping: false,
    channels: &[
        pos(
            "body",
            &[
                k(0.0, [0.0, 0.0, -6.0], LINEAR),
                k(0.1, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        pos(
            "wind_mid",
            &[
                k(0.0, [0.0, 0.0, -3.0], LINEAR),
                k(0.1, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        pos(
            "wind_top",
            &[
                k(0.0, [0.0, 0.0, -2.0], LINEAR),
                k(0.1, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
    ],
};
