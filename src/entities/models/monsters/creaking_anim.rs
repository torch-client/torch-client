#![allow(dead_code)]
#![allow(clippy::approx_constant, clippy::eq_op, clippy::excessive_precision)]

use crate::entities::keyframe::{AnimationDefinition, LINEAR, degree_vec, k, pos, rot, scale};

pub static CREAKING_WALK: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.125,
    looping: true,
    channels: &[
        rot(
            "upper_body",
            &[
                k(0.0, degree_vec(26.8802, -23.399, -9.0616), LINEAR),
                k(0.125, degree_vec(-2.2093, 5.9119, 0.0675), LINEAR),
                k(0.5417, degree_vec(23.0778, 14.2906, 4.6066), LINEAR),
                k(0.7083, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(0.875, degree_vec(7.5, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(26.8802, -23.399, -9.0616), LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0417, degree_vec(-17.5, -62.5, 0.0), LINEAR),
                k(0.0833, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4167, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4583, degree_vec(0.0, 15.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0417, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0833, degree_vec(-37.1532, 81.1131, -28.3621), LINEAR),
                k(1.125, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(12.5, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(-32.0, 0.0, 0.0), LINEAR),
                k(0.875, degree_vec(12.0, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(-15.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(-15.0, 0.0, 0.0), LINEAR),
                k(0.125, degree_vec(10.0, 0.0, 0.0), LINEAR),
                k(0.5417, degree_vec(-25.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(-9.0923, 0.0, 0.0), LINEAR),
                k(0.7917, degree_vec(-15.137, -66.7758, 13.9603), LINEAR),
                k(0.8333, degree_vec(-9.0923, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(10.0, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(-15.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(30.0, 0.0, 0.0), LINEAR),
                k(0.375, degree_vec(49.8924, -3.8282, 3.2187), LINEAR),
                k(0.5, degree_vec(17.5, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(-56.5613, -12.2403, -8.7374), LINEAR),
                k(0.9167, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_leg",
            &[
                k(0.0, [0.0, 0.0, 2.0], LINEAR),
                k(0.25, [0.0, -0.1846, 0.5979], LINEAR),
                k(0.375, [0.0, 0.0665, -2.2177], LINEAR),
                k(0.5, [0.0, -1.3563, -4.3474], LINEAR),
                k(0.625, [0.0, -0.1047, -1.6556], LINEAR),
                k(0.9167, [0.0, 0.0, -1.0], LINEAR),
                k(1.125, [0.0, 0.0, 2.0], LINEAR),
            ],
        ),
        rot(
            "right_leg",
            &[
                k(0.0, degree_vec(25.5305, 11.3125, 5.3525), LINEAR),
                k(0.125, degree_vec(-49.5628, 7.3556, 6.7933), LINEAR),
                k(0.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4583, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.9167, degree_vec(30.0, 0.0, 0.0), LINEAR),
                k(1.0417, degree_vec(55.0, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(25.5305, 11.3125, 5.3525), LINEAR),
            ],
        ),
        pos(
            "right_leg",
            &[
                k(0.0, [0.0, -0.9674, -3.6578], LINEAR),
                k(0.125, [0.0, 0.2979, -0.9411], LINEAR),
                k(0.25, [0.0, 0.3, -0.94], LINEAR),
                k(0.4583, [0.0, 0.3, 1.06], LINEAR),
                k(1.125, [0.0, -0.9674, -3.6578], LINEAR),
            ],
        ),
    ],
};

pub static CREAKING_ATTACK: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.7083,
    looping: true,
    channels: &[
        rot(
            "upper_body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(0.0, 45.0, 0.0), LINEAR),
                k(0.1667, degree_vec(-115.0, 67.5, -90.0), LINEAR),
                k(0.375, degree_vec(67.5, 0.0, 0.0), LINEAR),
                k(0.5417, degree_vec(0.0, 45.0, 0.0), LINEAR),
                k(0.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "upper_body",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.0833, [0.0, 0.0, 0.0], LINEAR),
                k(0.2917, [0.0, 2.7716, -1.1481], LINEAR),
                k(0.375, [0.0, 0.0, 0.0], LINEAR),
                k(0.5417, [0.0, 0.0, 0.0], LINEAR),
                k(0.7083, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        scale(
            "upper_body",
            &[
                k(0.0, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(0.7083, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, -45.0, 0.0), LINEAR),
                k(0.25, degree_vec(-11.25, -45.0, 0.0), LINEAR),
                k(0.2917, degree_vec(-117.3939, 76.6331, -130.1483), LINEAR),
                k(0.4167, degree_vec(-45.0, -45.0, 0.0), LINEAR),
                k(0.5, degree_vec(60.0, -45.0, 0.0), LINEAR),
                k(0.5833, degree_vec(60.0, -45.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, -45.0, 0.0), LINEAR),
                k(0.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.1667, [0.0, 0.0, 0.0], LINEAR),
                k(0.4167, [0.0, 0.0, 0.0], LINEAR),
                k(0.5, [0.3827, -0.5133, -0.7682], LINEAR),
                k(0.5833, [0.3827, -0.5133, -0.7682], LINEAR),
                k(0.625, [0.0, 0.0, 0.0], LINEAR),
                k(0.7083, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        scale(
            "head",
            &[
                k(0.1667, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(0.4167, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(
                    0.5,
                    [1.0 - 1.0, 1.2999999523162842 - 1.0, 1.0 - 1.0],
                    LINEAR,
                ),
                k(0.625, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(7.5, 0.0, 0.0), LINEAR),
                k(0.4583, degree_vec(55.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_arm",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.1667, [0.0, 0.0, 0.0], LINEAR),
                k(0.625, [0.0, 0.0, 0.0], LINEAR),
                k(0.7083, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "left_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_leg",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.1667, [0.0, 0.0, -2.0], LINEAR),
                k(0.625, [0.0, 0.0, -2.0], LINEAR),
                k(0.7083, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "right_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 45.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 45.0, 0.0), LINEAR),
                k(0.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_leg",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.1667, [0.7071, 0.0, 0.0], LINEAR),
                k(0.625, [0.7071, 0.0, 0.0], LINEAR),
                k(0.7083, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(10.3453, 14.7669, 2.664), LINEAR),
                k(0.4583, degree_vec(57.5, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.7083, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_arm",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.7083, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
    ],
};

pub static CREAKING_INVULNERABLE: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.2917,
    looping: false,
    channels: &[
        rot(
            "upper_body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(-5.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(5.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "upper_body",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.0833, [0.0, 0.0, 0.0], LINEAR),
                k(0.25, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(17.5, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(-15.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_arm",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.25, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(20.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(-15.0, 0.0, 0.0), LINEAR),
                k(0.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_arm",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.25, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
    ],
};

pub static CREAKING_DEATH: AnimationDefinition = AnimationDefinition {
    length_seconds: 2.25,
    looping: false,
    channels: &[
        rot(
            "upper_body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(-40.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(-5.0, 0.0, 0.0), LINEAR),
                k(0.2917, degree_vec(7.5, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(16.25, 0.0, 0.0), LINEAR),
                k(0.6667, degree_vec(29.0814, 62.5516, 26.5771), LINEAR),
                k(0.75, degree_vec(12.2115, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(10.25, 0.0, 0.0), LINEAR),
                k(1.0417, degree_vec(-47.64, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(21.96, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(12.5, 0.0, 0.0), LINEAR),
                k(2.25, degree_vec(17.3266, 7.9022, -0.1381), LINEAR),
            ],
        ),
        pos(
            "upper_body",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.0833, [0.0, -0.557, 1.2659], LINEAR),
                k(0.1667, [0.0, 2.0889, -0.3493], LINEAR),
                k(0.2917, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        scale(
            "upper_body",
            &[
                k(0.0, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
                k(
                    0.0833,
                    [1.0 - 1.0, 1.100000023841858 - 1.0, 1.0 - 1.0],
                    LINEAR,
                ),
                k(
                    0.1667,
                    [1.0 - 1.0, 0.8999999761581421 - 1.0, 1.0 - 1.0],
                    LINEAR,
                ),
                k(0.2917, [1.0 - 1.0, 1.0 - 1.0, 1.0 - 1.0], LINEAR),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.2917, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(1.5417, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(1.5833, degree_vec(-12.1479, -34.3927, 6.9326), LINEAR),
                k(1.6667, degree_vec(-10.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_arm",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.2917, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.2917, degree_vec(-10.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.8333, degree_vec(-4.4444, 0.0, 0.0), LINEAR),
                k(0.875, degree_vec(-26.7402, -78.831, 26.3025), LINEAR),
                k(0.9583, degree_vec(-5.5556, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(-10.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_arm",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.2917, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(-5.0, 0.0, 0.0), LINEAR),
                k(0.2917, degree_vec(10.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(2.5, 0.0, 0.0), LINEAR),
                k(0.5417, degree_vec(5.5, 0.0, 0.0), LINEAR),
                k(0.5833, degree_vec(-67.4168, -12.9552, -8.0231), LINEAR),
                k(0.6667, degree_vec(8.5, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(10.773, -29.5608, -5.3627), LINEAR),
                k(1.25, degree_vec(10.0, 0.0, 0.0), LINEAR),
                k(1.7917, degree_vec(10.0, 0.0, 0.0), LINEAR),
                k(1.8333, degree_vec(12.9625, 39.2735, 8.2901), LINEAR),
                k(1.9167, degree_vec(10.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "head",
            &[
                k(0.0, [0.0, 0.0, 0.0], LINEAR),
                k(0.2917, [0.0, 0.0, 0.0], LINEAR),
            ],
        ),
    ],
};
