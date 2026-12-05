use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::movement::LastSentInput;
use azalea_core::aabb::Aabb;
use azalea_core::hit_result::BlockHitResult;
use azalea_core::position::{BlockPos, Vec3};

use super::aim::WorldCells;
use super::target::{self, Cells, Me};
use super::{Run, block_of, usable};
use crate::modules::registry::scaffold as setting;
use crate::modules::sent::{self, Look};
use crate::modules::store;
use crate::session::SharedMutex;

#[derive(Clone, Copy)]
pub(super) struct Want {
    pub me: Me,
    pub bb: Aabb,
    pub sneak: bool,
}

pub(super) fn place(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    want: &Want,
) -> Option<Look> {
    let s = store();
    if run.place_timer <= s.num(setting::DELAY) as u32 {
        return None;
    }
    let reach = s.num(setting::REACH) as f64;
    let range = s.num(setting::SEARCH_RANGE) as i32;
    let ahead = s.num(setting::AHEAD) as f64;
    let secondary_use = bot.component::<LastSentInput>().is_ok_and(|i| i.0.shift);
    let mut sent_look = None;
    for _ in 0..s.num(setting::BLOCKS_PER_TICK).max(1.0) as u32 {
        let Some(item) = bot
            .component::<Inventory>()
            .ok()
            .and_then(|inv| block_of(inv.held_item()))
            .filter(|&k| usable(k))
        else {
            break;
        };
        let found = {
            let Ok(world) = bot.world() else {
                break;
            };
            let world = world.read();
            let c = WorldCells {
                world: &world,
                item,
            };
            pick(&c, want, ahead, range, reach)
        };
        let Some((hit, aim)) = found else {
            break;
        };
        let look = Look {
            yaw: want.me.yaw,
            pitch: aim.pitch,
        };
        if !crate::play::interaction::module_place(
            bot,
            shared,
            &hit,
            (look.pitch, look.yaw),
            secondary_use,
        ) {
            break;
        }
        run.place_timer = 0;
        sent_look = Some(look);
    }
    sent_look
}

fn pick(
    c: &impl Cells,
    want: &Want,
    ahead: f64,
    range: i32,
    reach: f64,
) -> Option<(BlockHitResult, Look)> {
    let me = &want.me;
    let eye = me.eye();
    let (mut x, mut z) = (me.pos[0] + me.vel[0], me.pos[2] + me.vel[2]);
    let feet = me.pos[1].floor() as i32;
    let (bx, bz) = me.column();
    if ahead > 0.0 && !me.jump && c.solid(BlockPos::new(bx, feet - 1, bz)) {
        if let Some((dx, dz)) = me.walk_dir() {
            x += dx * ahead;
            z += dz * ahead;
        }
    }
    let mut y = (me.pos[1] + me.vel[1] - 0.75).floor() as i32;
    if want.sneak && !me.jump {
        y -= 1;
    }
    let goal = BlockPos::new(x.floor() as i32, y.min(feet - 1), z.floor() as i32);
    if !c.replaceable(goal) {
        return None;
    }
    if let Some(click) = click_for(c, goal, eye, reach) {
        return Some(click);
    }

    let mut best: Option<(i64, (BlockHitResult, Look))> = None;
    for cx in bx - range..=bx + range {
        for cz in bz - range..=bz + range {
            for cy in feet - range..=feet + range {
                let p = BlockPos::new(cx, cy, cz);
                if !c.replaceable(p) || in_box(&want.bb, p) {
                    continue;
                }
                let d = {
                    let (dx, dy, dz) = (
                        (p.x - goal.x) as i64,
                        (p.y - goal.y) as i64,
                        (p.z - goal.z) as i64,
                    );
                    dx * dx + dy * dy + dz * dz
                };
                if best.as_ref().is_some_and(|(b, _)| *b <= d) {
                    continue;
                }
                if let Some(click) = click_for(c, p, eye, reach) {
                    best = Some((d, click));
                }
            }
        }
    }
    best.map(|(_, click)| click)
}

fn click_for(
    c: &impl Cells,
    p: BlockPos,
    eye: [f64; 3],
    reach: f64,
) -> Option<(BlockHitResult, Look)> {
    target::ALL.iter().find_map(|&d| {
        let neighbor = target::step(p, d);
        if !c.solid(neighbor) {
            return None;
        }
        let n = d.normal();
        let at = [
            p.x as f64 + 0.5 + n.x as f64 * 0.5,
            p.y as f64 + 0.5 + n.y as f64 * 0.5,
            p.z as f64 + 0.5 + n.z as f64 * 0.5,
        ];
        let (dx, dy, dz) = (at[0] - eye[0], at[1] - eye[1], at[2] - eye[2]);
        if dx * dx + dy * dy + dz * dz > reach * reach {
            return None;
        }
        let hit = BlockHitResult {
            location: Vec3::new(at[0], at[1], at[2]),
            miss: false,
            direction: d.opposite(),
            block_pos: neighbor,
            inside: false,
            world_border: false,
        };
        Some((hit, sent::look_at(eye, at)))
    })
}

fn in_box(bb: &Aabb, p: BlockPos) -> bool {
    bb.min.x < (p.x + 1) as f64
        && bb.max.x > p.x as f64
        && bb.min.y < (p.y + 1) as f64
        && bb.max.y > p.y as f64
        && bb.min.z < (p.z + 1) as f64
        && bb.max.z > p.z as f64
}
