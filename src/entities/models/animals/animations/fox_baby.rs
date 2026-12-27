#![allow(clippy::approx_constant, dead_code)]

use crate::entities::keyframe::{
    AnimationDefinition, CATMULL, LINEAR, degree_vec, k, pos, pos_vec, rot, scale, scale_vec,
};

pub static FOX_BABY_WALK: AnimationDefinition = AnimationDefinition {
    length_seconds: 0.5,
    looping: true,
    channels: &[
        rot("body", &[k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR)]),
        pos("body", &[k(0.0, pos_vec(0.0, 0.0, 0.0), LINEAR)]),
        rot("head", &[k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR)]),
        pos("head", &[k(0.0, pos_vec(0.0, -1.025, 0.0), LINEAR)]),
        rot(
            "right_hind_leg",
            &[
                k(0.0, degree_vec(-35.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(-35.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_hind_leg",
            &[
                k(0.0, pos_vec(0.05, 0.6, -0.02), LINEAR),
                k(0.25, pos_vec(0.05, 0.6, -0.02), LINEAR),
                k(0.5, pos_vec(0.05, 0.6, -0.02), LINEAR),
            ],
        ),
        scale(
            "right_hind_leg",
            &[k(0.0, scale_vec(1.0, 1.149999976158142, 1.0), LINEAR)],
        ),
        rot(
            "left_hind_leg",
            &[
                k(0.0, degree_vec(35.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(35.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_hind_leg",
            &[
                k(0.0, pos_vec(-0.05, 0.6, -0.02), LINEAR),
                k(0.25, pos_vec(-0.05, 0.6, -0.02), LINEAR),
                k(0.5, pos_vec(-0.05, 0.6, -0.02), LINEAR),
            ],
        ),
        scale(
            "left_hind_leg",
            &[k(0.0, scale_vec(1.0, 1.149999976158142, 1.0), LINEAR)],
        ),
        rot(
            "right_front_leg",
            &[
                k(0.0, degree_vec(35.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(-35.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(35.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "right_front_leg",
            &[k(0.0, pos_vec(0.05, 0.6, -0.4), LINEAR)],
        ),
        scale(
            "right_front_leg",
            &[k(0.0, scale_vec(1.0, 1.149999976158142, 1.0), LINEAR)],
        ),
        rot(
            "left_front_leg",
            &[
                k(0.0, degree_vec(-35.0, 0.0, 0.0), CATMULL),
                k(0.25, degree_vec(35.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(-35.0, 0.0, 0.0), CATMULL),
            ],
        ),
        pos(
            "left_front_leg",
            &[k(0.0, pos_vec(-0.05, 0.6, -0.4), LINEAR)],
        ),
        scale(
            "left_front_leg",
            &[k(0.0, scale_vec(1.0, 1.149999976158142, 1.0), LINEAR)],
        ),
        rot("tail", &[k(0.0, degree_vec(-2.5, 0.0, 0.0), CATMULL)]),
        pos("tail", &[k(0.0, pos_vec(0.0, -0.05, 0.0), CATMULL)]),
    ],
};
