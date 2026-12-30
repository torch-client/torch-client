use super::*;

fn click_aim(click: &Click, eye: [f64; 3]) -> [f64; 3] {
    let point = sight::point(click);
    if angle(sent::look_at(eye, point), click.look) <= 1.0 {
        return point;
    }
    let v = sent::view_vector(click.look);
    [
        eye[0] + v[0] * 2.0,
        eye[1] + v[1] * 2.0,
        eye[2] + v[2] * 2.0,
    ]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn place_stage(
    s: &Store,
    cell: BlockPos,
    want: BlockState,
    item: ItemKind,
    click: &Click,
    air: bool,
    fragile: bool,
    here: &Here,
) -> Stage {
    let turn = roll_range(s.range(setting::TURN));
    Stage::Place {
        cell,
        want,
        item,
        aim: click_aim(click, here.eye),
        look: click.look,
        turn,
        arm_at: here.now + delay_ticks(s),
        give_up_at: here.now + turn_ticks(angle(here.look, click.look), turn),
        misses: 0,
        air,
        fragile,
    }
}

pub(super) fn sensitive(w: &World, item: ItemKind, click: &Click, turn: f32, shift: f64) -> bool {
    sensitive_in(
        |p| w.get_block_state(p),
        (w.chunks.min_y(), w.chunks.height()),
        item,
        click,
        turn,
        shift,
    )
}

pub(super) fn sensitive_in(
    block_at: impl Fn(BlockPos) -> Option<BlockState> + Copy,
    (min_y, height): (i32, u32),
    item: ItemKind,
    click: &Click,
    turn: f32,
    shift: f64,
) -> bool {
    use azalea_core::position::Vec3;

    let held = ItemStack::new(item, 1);
    let at = |hit: &BlockHitResult, yaw: f32, pitch: f32| {
        crate::play::placement::predict_placed(
            &held, hit, yaw, pitch, false, min_y, height, block_at,
        )
    };
    let (yaw, pitch) = (click.look.yaw, click.look.pitch);
    let base = at(&click.hit, yaw, pitch);
    let looks = [
        (yaw + turn, pitch),
        (yaw - turn, pitch),
        (yaw, (pitch + turn).min(90.0)),
        (yaw, (pitch - turn).max(-90.0)),
    ];
    if looks.iter().any(|&(y, p)| at(&click.hit, y, p) != base) {
        return true;
    }
    use azalea_core::direction::Direction;
    let axes: [usize; 2] = match click.hit.direction {
        Direction::East | Direction::West => [1, 2],
        Direction::Up | Direction::Down => [0, 2],
        Direction::North | Direction::South => [0, 1],
    };
    let loc = [
        click.hit.location.x,
        click.hit.location.y,
        click.hit.location.z,
    ];
    axes.iter().any(|&i| {
        [shift, -shift].iter().any(|d| {
            let mut moved = loc;
            moved[i] += d;
            let hit = BlockHitResult {
                location: Vec3::new(moved[0], moved[1], moved[2]),
                ..click.hit.clone()
            };
            at(&hit, yaw, pitch) != base
        })
    })
}

fn steady(w: &World, item: ItemKind, click: &Click) -> bool {
    !sensitive(w, item, click, YAW_MARGIN, HIT_MARGIN)
}

pub(super) fn prefer_steady(w: &World, item: ItemKind, clicks: Vec<Click>) -> Vec<Click> {
    let steady: Vec<Click> = clicks
        .iter()
        .filter(|k| steady(w, item, k))
        .cloned()
        .collect();
    if steady.is_empty() { clicks } else { steady }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ClickKind {
    Block,
    Pour,
    Fill,
}

fn click_kind(item: ItemKind) -> ClickKind {
    match item {
        ItemKind::WaterBucket | ItemKind::LavaBucket => ClickKind::Pour,
        ItemKind::Bucket => ClickKind::Fill,
        _ => ClickKind::Block,
    }
}

pub(super) fn is_bucket(item: ItemKind) -> bool {
    click_kind(item) != ClickKind::Block
}

#[allow(unused_variables)]
pub(super) fn place_step(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    here: &Here,
    mode: BreakMode,
    out: &mut Out,
) -> bool {
    let Stage::Place {
        cell,
        want,
        item,
        aim,
        look,
        turn,
        arm_at,
        give_up_at,
        misses,
        air,
        fragile,
    } = run.stage
    else {
        return false;
    };
    let fluids = run.plan.fluids();
    let kind = click_kind(item);
    let still = state_at(bot, cell).is_some_and(|w| match kind {
        ClickKind::Fill => source(w),
        ClickKind::Pour => {
            judge(w, want, mode, fluids) == Verdict::Wrong && job(w, want, fluids) == Job::Pour
        }
        ClickKind::Block => {
            judge(w, want, mode, fluids) == Verdict::Wrong && job(w, want, fluids) == Job::Place
        }
    });
    if !still {
        run.stage = Stage::Choose;
        return true;
    }
    match hold(bot, run, here, item) {
        Held::Missing => {
            run.stage = Stage::Choose;
            return true;
        }
        Held::Moving => {
            out.look = Some(CameraAim { aim, turn });
            return false;
        }
        Held::Ready(_) => {}
    }
    out.look = Some(CameraAim { aim, turn });
    if here.now < arm_at {
        return false;
    }
    let want_at = Want {
        cell,
        state: Some(want),
    };
    let (sent_eye, sent_look) = sent::sent_view(bot).unwrap_or((here.eye, here.look));
    let live_look = sent::look_at(sent_eye, aim);
    let _ = look;
    let from_eye = (0..3)
        .map(|i| (aim[i] - sent_eye[i]).powi(2))
        .sum::<f64>()
        .sqrt();
    if from_eye > REACH {
        return miss(bot, run, here, (cell, want, item), turn, misses, air);
    }
    let settled = !fragile || angle(sent_look, live_look) <= FIRE_ANGLE;
    let fired = match (settled, air, run.click.as_ref(), kind) {
        (false, _, _, _) => Fired::NotAimed,
        (true, _, _, ClickKind::Pour) => place::bucket::fire_pour(bot, &want_at, REACH),
        (true, _, _, ClickKind::Fill) => place::bucket::fire_drain(bot, cell, REACH),
        (true, true, Some(click), ClickKind::Block) => fire_air(bot, shared, &want_at, click),
        _ => place::fire(bot, shared, &want_at, REACH),
    };
    match fired {
        Fired::Placed => {
            let shot = run.click.as_ref().map(|k| Shot::of(k, here.look, here.pos));
            match kind {
                ClickKind::Block => run.placed_own(cell, want, here.eye, here.now, shot),
                ClickKind::Pour => {
                    run.placed_as(cell, Expect::Exact(want), here.eye, here.now, shot);
                }
                ClickKind::Fill if run.refill.source == Some(cell) => {
                    run.worked(here.now);
                    run.refill.tries = 0;
                    run.refill.gone_since = None;
                    run.refill.filled_at = here.now;
                    run.loops.clear();
                }
                ClickKind::Fill => {
                    run.placed_as(cell, Expect::Drained, here.eye, here.now, shot);
                }
            }
            run.stage = Stage::Choose;
            true
        }
        Fired::NotAimed => {
            run.not_aimed += 1;
            if here.now < give_up_at {
                return false;
            }
            miss(bot, run, here, (cell, want, item), turn, misses, air)
        }
        Fired::Declined => {
            run.declined += 1;
            miss(bot, run, here, (cell, want, item), turn, misses, air)
        }
    }
}

pub(super) fn use_step(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    here: &Here,
    out: &mut Out,
) -> bool {
    let Stage::Use {
        cell,
        want,
        aim,
        turn,
        wait_until,
        give_up_at,
        clicks,
        budget,
    } = run.stage
    else {
        return false;
    };
    let Some(now_state) = state_at(bot, cell) else {
        return false;
    };
    if place::same_placement(now_state, want) {
        run.loops.clear();
        run.stage = Stage::Choose;
        return true;
    }
    if place::use_clicks(now_state, want).is_none() {
        run.stage = Stage::Choose;
        return true;
    }
    out.look = Some(CameraAim { aim, turn });
    if here.now < wait_until {
        return false;
    }
    if clicks >= budget {
        run.strike(cell, here.now);
        run.stage = Stage::Choose;
        return true;
    }
    let on_block = sent::sent_view(bot).is_some_and(|(eye, look)| looks_into(eye, look, cell));
    if !on_block {
        if here.now >= give_up_at {
            run.sight.fail(cell);
            run.strike(cell, here.now);
            run.stage = Stage::Choose;
            return true;
        }
        return false;
    }
    if crate::modules::auto_eat::eating() {
        return false;
    }
    empty_hand(bot);
    let hit = BlockHitResult {
        location: azalea_core::position::Vec3::new(aim[0], aim[1], aim[2]),
        miss: false,
        direction: face_of(cell, aim),
        block_pos: cell,
        inside: false,
        world_border: false,
    };
    crate::play::interaction::module_use_on(
        bot,
        shared,
        &hit,
        crate::session::InteractionHand::Main,
    );
    run.worked(here.now);
    run.stage = Stage::Use {
        cell,
        want,
        aim,
        turn,
        wait_until: here.now + SETTLE_TICKS,
        give_up_at: here.now + SETTLE_TICKS + turn_ticks(180.0, turn),
        clicks: clicks + 1,
        budget,
    };
    false
}

fn face_of(cell: BlockPos, p: [f64; 3]) -> azalea_core::direction::Direction {
    use azalea_core::direction::Direction;
    let d = [
        p[0] - f64::from(cell.x) - 0.5,
        p[1] - f64::from(cell.y) - 0.5,
        p[2] - f64::from(cell.z) - 0.5,
    ];
    let axis = (0..3)
        .max_by(|&a, &b| d[a].abs().total_cmp(&d[b].abs()))
        .unwrap_or(1);
    match (axis, d[axis] >= 0.0) {
        (0, true) => Direction::East,
        (0, false) => Direction::West,
        (1, true) => Direction::Up,
        (1, false) => Direction::Down,
        (_, true) => Direction::South,
        (_, false) => Direction::North,
    }
}

fn empty_hand(bot: &Client) {
    let slot = bot.component::<Inventory>().ok().and_then(|inv| {
        let menu = &inv.inventory_menu;
        let first = *menu.hotbar_slots_range().start();
        (0..9u8).find(|&h| {
            menu.slot(first + usize::from(h))
                .is_none_or(|s| s.is_empty())
        })
    });
    if let Some(slot) = slot {
        crate::play::interaction::select_hotbar_slot(bot, slot);
    }
}

fn looks_into(eye: [f64; 3], look: Look, cell: BlockPos) -> bool {
    let lo = [f64::from(cell.x), f64::from(cell.y), f64::from(cell.z)];
    sent::ray_hits(
        eye,
        sent::view_vector(look),
        REACH,
        lo,
        [lo[0] + 1.0, lo[1] + 1.0, lo[2] + 1.0],
    )
}

fn fire_air(bot: &Client, shared: &SharedMutex, want: &Want, click: &Click) -> Fired {
    let Some((eye, look)) = sent::sent_view(bot) else {
        return Fired::NotAimed;
    };
    if !looks_into(eye, look, want.cell) && angle(look, click.look) > FIRE_ANGLE {
        return Fired::NotAimed;
    }
    let fired = place::fire_at(bot, shared, want, &click.hit);
    fired
}

#[allow(clippy::too_many_arguments)]
pub(super) fn miss(
    bot: &Client,
    run: &mut Run,
    here: &Here,
    (cell, want, item): (BlockPos, BlockState, ItemKind),
    turn: f32,
    misses: u8,
    air: bool,
) -> bool {
    let misses = misses + 1;
    let fragile = matches!(run.stage, Stage::Place { fragile: true, .. });
    let again = if misses < MISS_TRIES {
        solve_again(bot, here, cell, want, item, air)
    } else {
        None
    };
    let Some(click) = again else {
        run.sight.fail(cell);
        run.click = None;
        run.click_eye = None;
        run.strike_why(cell, here.now, click_why(want, Some(item)));
        run.stage = Stage::Choose;
        return true;
    };
    run.stage = Stage::Place {
        cell,
        want,
        item,
        aim: click_aim(&click, here.eye),
        look: click.look,
        turn,
        arm_at: here.now + 1,
        give_up_at: here.now + turn_ticks(angle(here.look, click.look), turn),
        misses,
        air,
        fragile,
    };
    run.click = Some(click);
    run.click_eye = Some(here.eye);
    false
}

fn solve_again(
    bot: &Client,
    here: &Here,
    cell: BlockPos,
    want: BlockState,
    item: ItemKind,
    air: bool,
) -> Option<Click> {
    let world = bot.world().ok()?;
    let w = world.read();
    let job = match click_kind(item) {
        ClickKind::Block => Job::Place,
        ClickKind::Pour => Job::Pour,
        ClickKind::Fill => Job::Drain,
    };
    let t = Target {
        cell,
        job,
        want,
        item: Some(item),
        air,
    };
    match clicks_at(&w, &t, here.eye, true) {
        Reach::Clicks(clicks, _) => least_turn(&clicks, here.look).map(|(k, _)| k.clone()),
        _ => None,
    }
}

pub(super) fn fast_place(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    clicks: Vec<(BlockPos, BlockState, ItemKind, Click, bool)>,
    here: &Here,
) -> usize {
    let mut fired = 0;
    for (cell, want, item, click, air) in clicks {
        match hold(bot, run, here, item) {
            Held::Ready(_) => {}
            Held::Moving => break,
            Held::Missing => continue,
        }
        if place::fire_fast(bot, shared, &click) {
            let _ = air;
            fired += 1;
            let shot = Shot::of(&click, click.look, here.pos);
            run.placed_own(cell, want, here.eye, here.now, Some(shot));
        } else {
            run.declined += 1;
            run.sight.fail(cell);
        }
    }
    if fired > 0 {
        place::restore_look(bot);
    }
    fired
}
