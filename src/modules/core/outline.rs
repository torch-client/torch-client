use azalea_core::position::BlockPos;

use crate::renderer::world_draw::{self, Node};

pub type Box3 = ([f64; 3], [f64; 3]);

pub fn block_box(pos: BlockPos) -> Box3 {
    let min = [f64::from(pos.x), f64::from(pos.y), f64::from(pos.z)];
    (min, [min[0] + 1.0, min[1] + 1.0, min[2] + 1.0])
}

pub struct Outline {
    owner: &'static str,
    through: bool,
    shown: Option<(Box3, u32)>,
}

impl Outline {
    pub const fn new(owner: &'static str, through: bool) -> Outline {
        Outline {
            owner,
            through,
            shown: None,
        }
    }

    pub fn show(&mut self, b: Option<Box3>, argb: u32) {
        let want = b.map(|b| (b, argb));
        if want == self.shown {
            return;
        }
        self.shown = want;
        match want {
            Some(((min, max), argb)) => {
                world_draw::set(self.owner, vec![Node::boxed(min, max, argb, self.through)])
            }
            None => world_draw::clear(self.owner),
        }
    }

    pub fn clear(&mut self) {
        self.show(None, 0);
    }

    pub fn reset(&mut self) {
        self.shown = None;
        world_draw::clear(self.owner);
    }
}
