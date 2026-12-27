#![allow(clippy::excessive_precision)]

use crate::entities::keyframe::{
    AnimationDefinition, LINEAR, degree_vec, k, rot, scale, scale_vec,
};

pub static SWIMMING: AnimationDefinition = AnimationDefinition {
    length_seconds: 1.0,
    looping: true,
    channels: &[
        scale(
            "body",
            &[
                k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(0.5, scale_vec(1.0, 1.0, 1.2000000476837158), LINEAR),
                k(0.75, scale_vec(1.0, 1.0, 0.8999999761581421), LINEAR),
                k(0.875, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(1.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
            ],
        ),
        rot(
            "upper_mouth",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(30.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.875, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "upper_mouth",
            &[
                k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(0.5, scale_vec(1.0, 1.0, 1.399999976158142), LINEAR),
                k(0.75, scale_vec(1.0, 1.0, 0.8999999761581421), LINEAR),
                k(0.875, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(1.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
            ],
        ),
        scale(
            "inner_mouth",
            &[
                k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(
                    0.5,
                    scale_vec(0.800000011920929, 0.800000011920929, 1.0),
                    LINEAR,
                ),
                k(0.75, scale_vec(1.0, 1.0, 0.8999999761581421), LINEAR),
                k(0.875, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(1.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
            ],
        ),
        rot(
            "lower_mouth",
            &[
                k(0.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.5, degree_vec(-30.0, 0.0, 0.0), LINEAR),
                k(0.75, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(0.875, degree_vec(0.0, 0.0, 0.0), LINEAR),
                k(1.0, degree_vec(0.0, 0.0, 0.0), LINEAR),
            ],
        ),
        scale(
            "lower_mouth",
            &[
                k(0.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(0.5, scale_vec(1.0, 1.0, 1.399999976158142), LINEAR),
                k(0.75, scale_vec(1.0, 1.0, 0.8999999761581421), LINEAR),
                k(0.875, scale_vec(1.0, 1.0, 1.0), LINEAR),
                k(1.0, scale_vec(1.0, 1.0, 1.0), LINEAR),
            ],
        ),
    ],
};
