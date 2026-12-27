use std::f32::consts::{PI, TAU};
use std::sync::LazyLock;

pub const DEG_TO_RAD: f32 = 0.017_453_292;

pub const RAD_TO_DEG: f32 = 57.295_776;

pub fn clamp(value: f32, min: f32, max: f32) -> f32 {
    if value < min { min } else { value.min(max) }
}

pub fn positive_modulo(a: f32, b: f32) -> f32 {
    (a % b + b) % b
}

pub fn frac(x: f32) -> f32 {
    x - x.floor()
}

pub fn triangle_wave(value: f32, period: f32) -> f32 {
    ((value % period - period * 0.5).abs() - period * 0.25) / (period * 0.25)
}

pub fn lerp(t: f32, a: f32, b: f32) -> f32 {
    a + t * (b - a)
}

pub fn lerp_int(t: f32, a: i32, b: i32) -> i32 {
    a + (t * (b - a) as f32).floor() as i32
}

pub fn lerp_f64(t: f32, a: f64, b: f64) -> f64 {
    a + t as f64 * (b - a)
}

#[inline]
pub fn lerp_d(t: f64, a: f64, b: f64) -> f64 {
    a + t * (b - a)
}

pub fn wrap_degrees_f64(mut degrees: f64) -> f64 {
    degrees %= 360.0;
    if degrees >= 180.0 {
        degrees -= 360.0;
    }
    if degrees < -180.0 {
        degrees += 360.0;
    }
    degrees
}

pub fn rot_lerp_f64(t: f64, a: f64, b: f64) -> f64 {
    a + t * wrap_degrees_f64(b - a)
}

pub fn wrap_degrees(degrees: f32) -> f32 {
    wrap_degrees_f64(degrees as f64) as f32
}

pub fn rot_lerp(t: f32, from: f32, to: f32) -> f32 {
    from + t * wrap_degrees(to - from)
}

pub fn rot_lerp_rad(t: f32, from: f32, to: f32) -> f32 {
    let mut diff = to - from;
    while diff < -PI {
        diff += TAU;
    }
    while diff >= PI {
        diff -= TAU;
    }
    from + t * diff
}

pub fn wrap_rad(mut angle: f32) -> f32 {
    while angle >= PI {
        angle -= TAU;
    }
    while angle < -PI {
        angle += TAU;
    }
    angle
}

pub fn rot_lerp_capped(from: f32, to: f32, max: f32) -> f32 {
    from + wrap_degrees(to - from).clamp(-max, max)
}

pub fn progress(x: f32, start: f32, end: f32) -> f32 {
    ((x - start) / (end - start)).clamp(0.0, 1.0)
}

pub mod ease {
    use std::f32::consts::PI;

    pub fn in_quad(x: f32) -> f32 {
        x * x
    }

    pub fn out_quart(x: f32) -> f32 {
        let inv = 1.0 - x;
        1.0 - (inv * inv) * (inv * inv)
    }

    pub fn in_out_sine(x: f32) -> f32 {
        -((PI * x).cos() - 1.0) / 2.0
    }

    pub fn in_out_expo(x: f32) -> f32 {
        if x < 0.5 {
            if x == 0.0 {
                0.0
            } else {
                2.0f32.powf(20.0 * x - 10.0) / 2.0
            }
        } else if x == 1.0 {
            1.0
        } else {
            (2.0 - 2.0f32.powf(-20.0 * x + 10.0)) / 2.0
        }
    }

    pub fn out_back(x: f32) -> f32 {
        const C1: f32 = 1.701_58;
        const C3: f32 = 2.701_58;
        1.0 + C3 * (x - 1.0).powi(3) + C1 * (x - 1.0).powi(2)
    }

    pub fn out_cubic(x: f32) -> f32 {
        1.0 - (1.0 - x).powi(3)
    }

    pub fn out_circ(x: f32) -> f32 {
        (1.0 - (x - 1.0) * (x - 1.0)).sqrt()
    }

    pub fn in_circ(x: f32) -> f32 {
        1.0 - (1.0 - x * x).sqrt()
    }

    pub fn in_out_back(x: f32) -> f32 {
        const C2: f32 = 2.594_909_4;
        if x < 0.5 {
            4.0 * x * x * (7.189_819 * x - C2) / 2.0
        } else {
            let dt = 2.0 * x - 2.0;
            (dt * dt * ((C2 + 1.0) * dt + C2) + 2.0) / 2.0
        }
    }

    pub fn in_out_elastic(x: f32) -> f32 {
        if x == 0.0 {
            return 0.0;
        }
        if x == 1.0 {
            return 1.0;
        }
        let xd = x as f64;
        let sin = ((20.0 * xd - 11.125) * 1.396_263_480_186_462_4).sin();
        if x < 0.5 {
            (-(2.0f64.powf(20.0 * xd - 10.0) * sin) / 2.0) as f32
        } else {
            (2.0f64.powf(-20.0 * xd + 10.0) * sin / 2.0 + 1.0) as f32
        }
    }
}

pub fn as_8bit_channel(value: f32) -> u32 {
    (value * 255.0).floor() as u32
}

pub fn name_tag_text_alpha(background_alpha: f32) -> f32 {
    let alpha = ((background_alpha + 0.75) * 0.5).max(0.5);
    as_8bit_channel(alpha) as f32 / 255.0
}

pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(crate) static SRGB_BYTES: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| srgb_to_linear(i as f32 / 255.0)));

pub fn srgb_byte_to_linear(c: u8) -> f32 {
    SRGB_BYTES[c as usize]
}

pub fn rgb_to_linear(rgb: u32) -> [f32; 4] {
    let table = &*SRGB_BYTES;
    let channel = |shift: u32| table[(rgb >> shift) as usize & 0xFF];
    [channel(16), channel(8), channel(0), 1.0]
}

pub fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[cfg(test)]
mod tests {
    use super::ease::*;
    use super::*;

    #[test]
    fn radians_wrap_into_half_open_pi_range() {
        assert_eq!(wrap_rad(0.5), 0.5);
        assert!((wrap_rad(PI + 0.25) - (0.25 - PI)).abs() < 1e-5);
        assert!((wrap_rad(-PI - 0.25) - (PI - 0.25)).abs() < 1e-5);
    }

    #[test]
    fn the_byte_table_is_the_transfer_function() {
        for c in 0..=255u8 {
            assert_eq!(
                srgb_byte_to_linear(c),
                srgb_to_linear(c as f32 / 255.0),
                "{c}"
            );
        }
        let [r, g, b] = [0x12, 0xAB, 0xFF].map(srgb_byte_to_linear);
        assert_eq!(rgb_to_linear(0x40_12_AB_FF), [r, g, b, 1.0]);
    }

    #[test]
    fn the_two_conversion_constants_round_trip() {
        assert!((DEG_TO_RAD * RAD_TO_DEG - 1.0).abs() < 1e-6);
        assert!((180.0 * DEG_TO_RAD - PI).abs() < 1e-5);
    }

    #[test]
    fn wrapping_is_half_open_at_the_top() {
        assert_eq!(wrap_degrees(0.0), 0.0);
        assert_eq!(wrap_degrees(180.0), -180.0);
        assert_eq!(wrap_degrees(-180.0), -180.0);
        assert!((wrap_degrees(370.0) - 10.0).abs() < 1e-4);
        assert!((wrap_degrees(-370.0) + 10.0).abs() < 1e-4);
    }

    #[test]
    fn rotation_lerps_take_the_short_way() {
        assert!((rot_lerp(0.5, 350.0, 10.0) - 360.0).abs() < 1e-4);
        let from = 350.0 * DEG_TO_RAD;
        let to = 10.0 * DEG_TO_RAD;
        assert!((rot_lerp_rad(0.5, from, to) - 360.0 * DEG_TO_RAD).abs() < 1e-4);
    }

    #[test]
    fn the_capped_lerp_never_oversteps() {
        assert!((rot_lerp_capped(0.0, 90.0, 10.0) - 10.0).abs() < 1e-4);
        assert!((rot_lerp_capped(0.0, -90.0, 10.0) + 10.0).abs() < 1e-4);
        assert!((rot_lerp_capped(0.0, 5.0, 10.0) - 5.0).abs() < 1e-4);
    }

    #[test]
    fn progress_clamps_outside_its_window() {
        assert_eq!(progress(5.0, 10.0, 20.0), 0.0);
        assert_eq!(progress(25.0, 10.0, 20.0), 1.0);
        assert!((progress(15.0, 10.0, 20.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn every_easing_runs_from_zero_to_one() {
        for f in [
            in_quad as fn(f32) -> f32,
            out_quart,
            in_out_sine,
            in_out_expo,
            out_back,
        ] {
            assert!(f(0.0).abs() < 1e-6);
            assert!((f(1.0) - 1.0).abs() < 1e-6);
        }
    }

    #[test]
    fn out_back_overshoots_before_it_settles() {
        assert!(out_back(0.7) > 1.0);
    }
}
