use bevy::math::Vec2;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub gain: Vec2,
    pub dead_zone: f32,
    pub smoothing: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Filter {
    rate: Vec2,
}

impl Filter {
    pub fn turn(&mut self, angle: Vec2, secs: f32, settings: &Settings) -> Vec2 {
        if secs <= 0.0 {
            return Vec2::ZERO;
        }
        let rate = angle / secs;
        if settings.smoothing > 0.0 {
            self.rate += (rate - self.rate) * (1.0 - (-secs / settings.smoothing).exp());
        } else {
            self.rate = rate;
        }
        let speed = self.rate.length();
        if speed <= settings.dead_zone {
            return Vec2::ZERO;
        }
        self.rate * ((speed - settings.dead_zone) / speed) * secs * settings.gain
    }
}

#[cfg(target_os = "android")]
#[derive(Default)]
pub struct Gyro {
    reader: crate::platform::gyro::Reader,
    filter: Filter,
}

#[cfg(target_os = "android")]
impl Gyro {
    pub fn turn(&mut self, options: &crate::gui::GuiOptions) -> Vec2 {
        if !options.gyro {
            return Vec2::ZERO;
        }
        let Some(turn) = self.reader.take() else {
            self.filter = Filter::default();
            return Vec2::ZERO;
        };
        let gain =
            |percent: u32, invert: bool| percent as f32 / if invert { -100.0 } else { 100.0 };
        let settings = Settings {
            gain: Vec2::new(
                gain(options.gyro_sensitivity_x, options.gyro_invert_x),
                gain(options.gyro_sensitivity_y, options.gyro_invert_y),
            ),
            dead_zone: options.gyro_dead_zone as f32 / 10.0,
            smoothing: options.gyro_smoothing as f32 / 1000.0,
        };
        let angle = Vec2::new(-turn.up.to_degrees(), -turn.right.to_degrees());
        self.filter.turn(angle, turn.secs, &settings) * crate::modules::zoom::look_ratio()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAIN: Settings = Settings {
        gain: Vec2::ONE,
        dead_zone: 0.0,
        smoothing: 0.0,
    };

    #[test]
    fn the_camera_turns_as_far_as_the_phone() {
        let turn = Filter::default().turn(Vec2::new(2.0, -1.0), 0.01, &PLAIN);
        assert!(turn.abs_diff_eq(Vec2::new(2.0, -1.0), 1e-4));
    }

    #[test]
    fn each_axis_has_its_own_gain() {
        let settings = Settings {
            gain: Vec2::new(2.0, -0.5),
            ..PLAIN
        };
        let turn = Filter::default().turn(Vec2::new(1.0, 1.0), 0.01, &settings);
        assert!(turn.abs_diff_eq(Vec2::new(2.0, -0.5), 1e-4));
    }

    #[test]
    fn the_dead_zone_comes_off_the_speed() {
        let settings = Settings {
            dead_zone: 1.0,
            ..PLAIN
        };
        let mut filter = Filter::default();
        assert_eq!(
            filter.turn(Vec2::new(0.009, 0.0), 0.01, &settings),
            Vec2::ZERO
        );
        let turn = filter.turn(Vec2::new(0.03, 0.0), 0.01, &settings);
        assert!(turn.abs_diff_eq(Vec2::new(0.02, 0.0), 1e-5));
    }

    #[test]
    fn smoothing_keeps_the_whole_turn() {
        let settings = Settings {
            smoothing: 0.05,
            ..PLAIN
        };
        let mut filter = Filter::default();
        let first = filter.turn(Vec2::new(1.0, 0.0), 0.005, &settings);
        assert!(first.x > 0.0 && first.x < 0.2);
        let rest: f32 = (0..400)
            .map(|_| filter.turn(Vec2::ZERO, 0.005, &settings).x)
            .sum();
        assert!((first.x + rest - 1.0).abs() < 1e-2);
    }

    #[test]
    fn a_frame_without_a_reading_is_skipped() {
        let settings = Settings {
            smoothing: 0.05,
            ..PLAIN
        };
        let mut filter = Filter::default();
        filter.turn(Vec2::new(1.0, 0.0), 0.005, &settings);
        let before = filter.rate;
        assert_eq!(filter.turn(Vec2::ZERO, 0.0, &settings), Vec2::ZERO);
        assert_eq!(filter.rate, before);
    }
}
