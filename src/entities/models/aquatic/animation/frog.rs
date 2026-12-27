#![allow(clippy::excessive_precision)]

use crate::entities::keyframe::{
    AnimationDefinition, CATMULL, LINEAR, degree_vec, k, pos, pos_vec, rot, scale, scale_vec,
};

pub static FROG_CROAK: AnimationDefinition = AnimationDefinition {
    length_seconds: 3.0,
    looping: false,
    channels: &[
        pos(
            "croaking_body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.375, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4167, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4583, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(2.9583, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(3.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "croaking_body",
            &[
                k(0.0, scale_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.375, scale_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4167, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(0.4583, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(
                    0.5417,
                    scale_vec(1.2999999523162842, 2.0999999046325684, 1.600000023841858),
                    LINEAR,
                ),
                k(
                    0.625,
                    scale_vec(1.2999999523162842, 2.0999999046325684, 1.600000023841858),
                    LINEAR,
                ),
                k(0.7083, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(2.25, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(
                    2.3333,
                    scale_vec(1.2999999523162842, 2.0999999046325684, 1.600000023841858),
                    LINEAR,
                ),
                k(
                    2.4167,
                    scale_vec(1.2999999523162842, 2.0999999046325684, 1.600000023841858),
                    LINEAR,
                ),
                k(2.5, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(2.5833, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(
                    2.6667,
                    scale_vec(1.2999999523162842, 2.0999999046325684, 1.600000023841858),
                    LINEAR,
                ),
                k(
                    2.875,
                    scale_vec(1.2999999523162842, 2.0999999046325684, 1.600000023841858),
                    LINEAR,
                ),
                k(2.9583, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(3.0, scale_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static FROG_WALK: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.25,
    looping: true,
    channels: &[
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(0.0, -5.0, 0.0), LINEAR),
                k(0.2917, degree_vec(7.5, -2.67, -7.5), LINEAR),
                k(0.625, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.7917, degree_vec(22.5, 0.0, 0.0), LINEAR),
                k(1.125, degree_vec(-45.0, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(0.0, -5.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_arm",
            &[
                k(0.0, pos_vec(0.0, 0.1, -2.0), LINEAR),
                k(0.2917, pos_vec(-0.5, -0.25, -0.13), LINEAR),
                k(0.625, pos_vec(-0.5, 0.1, 2.0), LINEAR),
                k(0.9583, pos_vec(0.5, 1.0, -0.11), LINEAR),
                k(1.25, pos_vec(0.0, 0.1, -2.0), LINEAR),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.125, degree_vec(22.5, 0.0, 0.0), LINEAR),
                k(0.4583, degree_vec(-45.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(0.0, 5.0, 0.0), LINEAR),
                k(0.9583, degree_vec(7.5, 2.33, 7.5), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_arm",
            &[
                k(0.0, pos_vec(0.5, 0.1, 2.0), LINEAR),
                k(0.2917, pos_vec(-0.5, 1.0, 0.12), LINEAR),
                k(0.625, pos_vec(0.0, 0.1, -2.0), LINEAR),
                k(0.9583, pos_vec(0.5, -0.25, -0.13), LINEAR),
                k(1.25, pos_vec(0.5, 0.1, 2.0), LINEAR),
            ],
        ),
        rot(
            "left_leg",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.2917, degree_vec(45.0, 0.0, 0.0), LINEAR),
                k(0.625, degree_vec(-45.0, 0.0, 0.0), LINEAR),
                k(0.7917, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_leg",
            &[
                k(0.0, pos_vec(0.0, 0.1, 1.2), LINEAR),
                k(0.1667, pos_vec(0.0, 0.1, 2.0), LINEAR),
                k(0.4583, pos_vec(0.0, 2.0, 1.06), LINEAR),
                k(0.7917, pos_vec(0.0, 0.1, -1.0), LINEAR),
                k(1.25, pos_vec(0.0, 0.1, 1.2), LINEAR),
            ],
        ),
        rot(
            "right_leg",
            &[
                k(0.0, degree_vec(-33.75, 0.0, 0.0), LINEAR),
                k(0.0417, degree_vec(-45.0, 0.0, 0.0), LINEAR),
                k(0.1667, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.7917, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.9583, degree_vec(45.0, 0.0, 0.0), LINEAR),
                k(1.25, degree_vec(-33.75, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_leg",
            &[
                k(0.0, pos_vec(0.0, 1.14, 0.11), LINEAR),
                k(0.1667, pos_vec(0.0, 0.1, -1.0), LINEAR),
                k(0.7917, pos_vec(0.0, 0.1, 2.0), LINEAR),
                k(1.125, pos_vec(0.0, 2.0, 0.95), LINEAR),
                k(1.25, pos_vec(0.0, 1.14, 0.11), LINEAR),
            ],
        ),
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 5.0, 0.0), LINEAR),
                k(0.2917, degree_vec(-7.5, 0.33, 7.5), LINEAR),
                k(0.625, degree_vec(0.0, -5.0, 0.0), LINEAR),
                k(0.9583, degree_vec(-7.5, 0.33, -7.5), LINEAR),
                k(1.25, degree_vec(0.0, 5.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static FROG_JUMP: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.5,
    looping: false,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(-22.5, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(-22.5, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "body",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(-56.14, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(-56.14, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_arm",
            &[
                k(0.0, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 1.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(-56.14, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(-56.14, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_arm",
            &[
                k(0.0, pos_vec(0.0, 1.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 1.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "left_leg",
            &[
                k(0.0, degree_vec(45.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(45.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "left_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        rot(
            "right_leg",
            &[
                k(0.0, degree_vec(45.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(45.0, 0.0, 0.0), LINEAR),
            ],
        ),
        pos(
            "right_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, pos_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
    ],
};

pub static FROG_TONGUE: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.5,
    looping: false,
    channels: &[
        rot(
            "head",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(-60.0, 0.0, 0.0), LINEAR),
                k(0.4167, degree_vec(-60.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "head",
            &[
                k(0.0, degree_vec(1.0, 1.0, 1.0), LINEAR),
                k(0.0833, degree_vec(0.998, 1.0, 1.0), LINEAR),
                k(0.4167, degree_vec(0.998, 1.0, 1.0), LINEAR),
                k(0.5, degree_vec(1.0, 1.0, 1.0), LINEAR),
            ],
        ),
        rot(
            "tongue",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.0833, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.4167, degree_vec(-18.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "tongue",
            &[
                k(0.0833, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(0.1667, scale_vec(0.5, 1.0, 5.0), LINEAR),
                k(0.4167, scale_vec(1.0, 1.0, 1.0), LINEAR),
            ],
        ),
    ],
};

pub static FROG_SWIM: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.04167,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.3333, degree_vec(10.0, 0.0, 0.0), CATMULL),
                k(0.6667, degree_vec(-10.0, 0.0, 0.0), CATMULL),
                k(1.0417, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(90.0, 22.5, 0.0), CATMULL),
                k(0.4583, degree_vec(45.0, 22.5, 0.0), CATMULL),
                k(0.6667, degree_vec(-22.5, -22.5, -22.5), CATMULL),
                k(0.875, degree_vec(-45.0, -22.5, 0.0), CATMULL),
                k(0.9583, degree_vec(22.5, 0.0, 22.5), CATMULL),
                k(1.0417, degree_vec(90.0, 22.5, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_arm",
            &[
                k(0.0, pos_vec(0.0, -0.64, 2.0), CATMULL),
                k(0.4583, pos_vec(0.0, -0.64, 0.0), CATMULL),
                k(0.6667, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.875, pos_vec(0.0, -0.27, -1.14), CATMULL),
                k(0.9583, pos_vec(0.0, -1.45, 0.43), CATMULL),
                k(1.0417, pos_vec(0.0, -0.64, 2.0), CATMULL),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(90.0, -22.5, 0.0), CATMULL),
                k(0.4583, degree_vec(45.0, -22.5, 0.0), CATMULL),
                k(0.6667, degree_vec(-22.5, 22.5, 22.5), CATMULL),
                k(0.875, degree_vec(-45.0, 22.5, 0.0), CATMULL),
                k(0.9583, degree_vec(22.5, 0.0, -22.5), CATMULL),
                k(1.0417, degree_vec(90.0, -22.5, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_arm",
            &[
                k(0.0, pos_vec(0.0, -0.64, 2.0), CATMULL),
                k(0.4583, pos_vec(0.0, -0.64, 0.0), CATMULL),
                k(0.6667, pos_vec(0.0, 0.0, 0.0), CATMULL),
                k(0.875, pos_vec(0.0, -0.27, -1.14), CATMULL),
                k(0.9583, pos_vec(0.0, -1.45, 0.43), CATMULL),
                k(1.0417, pos_vec(0.0, -0.64, 2.0), CATMULL),
            ],
        ),
        rot(
            "left_leg",
            &[
                k(0.0, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.4583, degree_vec(67.5, -45.0, 0.0), CATMULL),
                k(0.7917, degree_vec(90.0, 45.0, 0.0), CATMULL),
                k(0.9583, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(1.0417, degree_vec(90.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_leg",
            &[
                k(0.0, pos_vec(-2.5, 0.0, 1.0), CATMULL),
                k(0.25, pos_vec(-2.0, 0.0, 1.0), CATMULL),
                k(0.4583, pos_vec(1.0, -2.0, -1.0), CATMULL),
                k(0.7917, pos_vec(0.58, 0.0, -2.83), CATMULL),
                k(0.9583, pos_vec(-2.5, 0.0, 1.0), CATMULL),
                k(1.0417, pos_vec(-2.5, 0.0, 1.0), CATMULL),
            ],
        ),
        rot(
            "right_leg",
            &[
                k(0.0, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(0.4583, degree_vec(67.5, 45.0, 0.0), CATMULL),
                k(0.7917, degree_vec(90.0, -45.0, 0.0), CATMULL),
                k(0.9583, degree_vec(90.0, 0.0, 0.0), CATMULL),
                k(1.0417, degree_vec(90.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_leg",
            &[
                k(0.0, pos_vec(2.5, 0.0, 1.0), CATMULL),
                k(0.25, pos_vec(2.0, 0.0, 1.0), CATMULL),
                k(0.4583, pos_vec(-1.0, -2.0, -1.0), CATMULL),
                k(0.7917, pos_vec(-0.58, 0.0, -2.83), CATMULL),
                k(0.9583, pos_vec(2.5, 0.0, 1.0), CATMULL),
                k(1.0417, pos_vec(2.5, 0.0, 1.0), CATMULL),
            ],
        ),
    ],
};

pub static FROG_IDLE_WATER: AnimationDefinition = AnimationDefinition {
    length_seconds: 3.0,
    looping: true,
    channels: &[
        rot(
            "body",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
                k(1.625, degree_vec(-10.0, 0.0, 0.0), CATMULL),
                k(3.0, degree_vec(0.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, -22.5), CATMULL),
                k(2.2083, degree_vec(0.0, 0.0, -45.0), CATMULL),
                k(3.0, degree_vec(0.0, 0.0, -22.5), CATMULL),
            ],
        ),
        pos(
            "left_arm",
            &[
                k(0.0, pos_vec(-1.0, 0.0, 0.0), CATMULL),
                k(2.2083, pos_vec(-1.0, -0.5, 0.0), CATMULL),
                k(3.0, pos_vec(-1.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "right_arm",
            &[
                k(0.0, degree_vec(0.0, 0.0, 22.5), CATMULL),
                k(2.2083, degree_vec(0.0, 0.0, 45.0), CATMULL),
                k(3.0, degree_vec(0.0, 0.0, 22.5), CATMULL),
            ],
        ),
        pos(
            "right_arm",
            &[
                k(0.0, pos_vec(1.0, 0.0, 0.0), CATMULL),
                k(2.2083, pos_vec(1.0, -0.5, 0.0), CATMULL),
                k(3.0, pos_vec(1.0, 0.0, 0.0), CATMULL),
            ],
        ),
        rot(
            "left_leg",
            &[
                k(0.0, degree_vec(22.5, -22.5, 0.0), CATMULL),
                k(1.0, degree_vec(22.5, -22.5, -45.0), CATMULL),
                k(3.0, degree_vec(22.5, -22.5, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 1.0), CATMULL),
                k(1.0, pos_vec(0.0, -1.0, 1.0), CATMULL),
                k(3.0, pos_vec(0.0, 0.0, 1.0), CATMULL),
            ],
        ),
        rot(
            "right_leg",
            &[
                k(0.0, degree_vec(22.5, 22.5, 0.0), CATMULL),
                k(1.0, degree_vec(22.5, 22.5, 45.0), CATMULL),
                k(3.0, degree_vec(22.5, 22.5, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_leg",
            &[
                k(0.0, pos_vec(0.0, 0.0, 1.0), CATMULL),
                k(1.0, pos_vec(0.0, -1.0, 1.0), CATMULL),
                k(3.0, pos_vec(0.0, 0.0, 1.0), CATMULL),
            ],
        ),
    ],
};
