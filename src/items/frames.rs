#![cfg_attr(not(feature = "animated_textures"), allow(dead_code))]

use std::collections::HashMap;
use std::sync::Arc;
#[cfg(feature = "animated_textures")]
use std::sync::atomic::{AtomicBool, Ordering};

use image::RgbaImage;
use parking_lot::Mutex;

use crate::renderer::atlas_meta::AnimLayout;

#[cfg(feature = "animated_textures")]
static ANIMATED: AtomicBool = AtomicBool::new(false);

pub fn animated() -> bool {
    #[cfg(feature = "animated_textures")]
    return ANIMATED.load(Ordering::Acquire);
    #[cfg(not(feature = "animated_textures"))]
    false
}

#[cfg(feature = "animated_textures")]
pub fn set_animated(on: bool) {
    ANIMATED.store(on, Ordering::Release);
}

const MAX_BYTES: usize = 8 << 20;

pub struct TexFrames {
    pub w: u32,
    pub h: u32,
    frames: Vec<Box<[u8]>>,
    steps: Vec<(u32, u64)>,
    interpolate: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub frame: u32,
    pub next: u32,
    pub share: u32,
}

impl TexFrames {
    pub fn cut(layout: &AnimLayout, image: &RgbaImage) -> Option<TexFrames> {
        let first = layout.rect(layout.steps[0].0);
        let row = first.w as usize * 4;
        let bytes = row * first.h as usize;
        let across = image.width() as usize * 4;
        let mut seen: HashMap<u32, u32> = HashMap::new();
        let mut frames: Vec<Box<[u8]>> = Vec::new();
        let mut steps = Vec::with_capacity(layout.steps.len());
        let mut end = 0;
        for &(index, time) in &layout.steps {
            let frame = match seen.get(&index) {
                Some(&frame) => frame,
                None => {
                    if (frames.len() + 1) * bytes > MAX_BYTES {
                        return None;
                    }
                    let rect = layout.rect(index);
                    let mut pixels = Vec::with_capacity(bytes);
                    for y in rect.y..rect.y + rect.h {
                        let at = y as usize * across + rect.x as usize * 4;
                        pixels.extend_from_slice(&image.as_raw()[at..at + row]);
                    }
                    frames.push(pixels.into_boxed_slice());
                    let frame = frames.len() as u32 - 1;
                    seen.insert(index, frame);
                    frame
                }
            };
            end += u64::from(time);
            steps.push((frame, end));
        }
        Some(TexFrames {
            w: first.w,
            h: first.h,
            frames,
            steps,
            interpolate: layout.interpolate,
        })
    }

    pub fn at(&self, ticks: u64, mix: bool) -> Shown {
        let total = self.steps.last().map_or(1, |step| step.1).max(1);
        let tick = ticks % total;
        let step = self.steps.partition_point(|&(_, end)| end <= tick);
        let (frame, end) = self.steps[step];
        let start = step.checked_sub(1).map_or(0, |before| self.steps[before].1);
        let next = self.steps[(step + 1) % self.steps.len()].0;
        let share = if mix && self.interpolate && next != frame {
            ((tick - start) as f32 / (end - start) as f32 * 1000.0) as u32
        } else {
            0
        };
        Shown {
            frame,
            next: if share == 0 { frame } else { next },
            share,
        }
    }

    pub fn pixels(&self, frame: u32) -> &[u8] {
        &self.frames[frame as usize]
    }

    pub fn count(&self) -> u32 {
        self.frames.len() as u32
    }

    pub fn transparent(&self, frame: u32, x: i32, y: i32) -> bool {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return true;
        }
        self.pixels(frame)[(y as usize * self.w as usize + x as usize) * 4 + 3] == 0
    }
}

pub struct Placed {
    pub x: u32,
    pub tex: Arc<TexFrames>,
}

pub struct ItemFrames {
    pub size: (u32, u32),
    pub sprites: Vec<Placed>,
    pub shown: Mutex<Vec<Shown>>,
}

impl ItemFrames {
    pub fn new(size: (u32, u32), sprites: Vec<Placed>) -> ItemFrames {
        let shown = sprites
            .iter()
            .map(|sprite| sprite.tex.at(0, false))
            .collect();
        ItemFrames {
            size,
            sprites,
            shown: Mutex::new(shown),
        }
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::renderer::atlas_meta::{SpriteLayout, parse_meta};

    pub(in crate::items) fn cut(json: &str, image: &RgbaImage) -> Option<TexFrames> {
        let meta = parse_meta(json.as_bytes()).expect("has an animation section");
        let SpriteLayout::Animated(layout) =
            SpriteLayout::of(Some(&meta), image.width(), image.height())
        else {
            panic!("not animated: {json}")
        };
        TexFrames::cut(&layout, image)
    }

    fn grid() -> RgbaImage {
        RgbaImage::from_fn(4, 4, |x, y| {
            image::Rgba([(y / 2 * 2 + x / 2) as u8, 0, 0, 255])
        })
    }

    #[test]
    fn a_grid_is_cut_by_row_and_column() {
        let tex = cut(r#"{"animation":{"width":2,"height":2}}"#, &grid()).unwrap();
        assert_eq!((tex.w, tex.h, tex.count()), (2, 2, 4));
        for frame in 0..4 {
            assert!(
                tex.pixels(frame)
                    .chunks(4)
                    .all(|p| p == [frame as u8, 0, 0, 255]),
                "{frame}"
            );
        }
    }

    #[test]
    fn repeated_frames_are_kept_once() {
        let tex = cut(
            r#"{"animation":{"width":2,"height":2,"frames":[3,1,3]}}"#,
            &grid(),
        )
        .unwrap();
        assert_eq!(tex.count(), 2);
        let shown: Vec<u8> = (0..4)
            .map(|t| tex.pixels(tex.at(t, false).frame)[0])
            .collect();
        assert_eq!(shown, [3, 1, 3, 3]);
    }

    #[test]
    fn the_frame_follows_each_steps_time() {
        let json = r#"{"animation":{"width":2,"height":2,"frames":[{"index":0,"time":2},1,{"index":2,"time":3}]}}"#;
        let tex = cut(json, &grid()).unwrap();
        let frames: Vec<u32> = (0..8).map(|t| tex.at(t, false).frame).collect();
        assert_eq!(frames, [0, 0, 1, 2, 2, 2, 0, 0]);
    }

    #[test]
    fn mixing_is_thousandths_and_wraps() {
        let tex = cut(
            r#"{"animation":{"width":2,"height":2,"frametime":3,"interpolate":true}}"#,
            &grid(),
        )
        .unwrap();
        assert_eq!(
            tex.at(0, true),
            Shown {
                frame: 0,
                next: 0,
                share: 0
            }
        );
        assert_eq!(
            tex.at(1, true),
            Shown {
                frame: 0,
                next: 1,
                share: 333
            }
        );
        assert_eq!(
            tex.at(11, true),
            Shown {
                frame: 3,
                next: 0,
                share: 666
            }
        );
        assert_eq!(
            tex.at(1, false),
            Shown {
                frame: 0,
                next: 0,
                share: 0
            }
        );
    }

    #[test]
    fn a_strip_past_the_limit_is_refused() {
        assert!(cut(r#"{"animation":{}}"#, &RgbaImage::new(1024, 3072)).is_none());
        assert!(
            cut(
                r#"{"animation":{"frames":[0,1,0]}}"#,
                &RgbaImage::new(1024, 3072)
            )
            .is_some()
        );
    }
}
