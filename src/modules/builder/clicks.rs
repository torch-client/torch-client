use super::*;

#[derive(Clone, Copy)]
pub(super) struct Cand {
    pub(super) pos: BlockPos,
    pub(super) want: BlockState,
    pub(super) world: BlockState,
    pub(super) job: Job,
}

pub(super) enum Clicks {
    Ready(Vec<(BlockPos, BlockState, ItemKind, Click, bool)>),
    Solving,
    None,
}

pub(super) struct Found {
    pub(super) cands: Vec<Cand>,
    brk: Option<(BlockPos, BlockState, [f64; 3])>,
    usable: Option<(BlockPos, BlockState, [f64; 3])>,
    pub(super) clicks: Clicks,
    pub(super) far: Vec<(BlockPos, u8)>,
    unsolved: Vec<(Cand, u8)>,
    floating: Vec<BlockPos>,
    supported: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn choose(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    s: &Store,
    here: &Here,
    stock: &Stock,
    mode: BreakMode,
    out: &mut Out,
) -> bool {
    let Ok(world) = bot.world() else {
        return false;
    };
    if run
        .nudge
        .is_some_and(|n| !n.there && here.feet == n.stand && !here.creative.flying)
    {
        return false;
    }
    let fast = s.choice(setting::MODE) == BuildMode::Fast;
    let clicks_wanted = if fast {
        (s.num(setting::PER_TICK) as usize).clamp(1, 8)
    } else {
        1
    };
    let plug = if stock.has(ItemKind::Bucket) {
        None
    } else {
        support_block(bot, here.creative.on)
    };
    let found = {
        let w = world.read();
        look_around(&w, run, here, stock, mode, fast, clicks_wanted, plug)
    };
    run.missing = missing(&found.cands, stock);

    if let Some((pos, state, aim)) = found.brk {
        if run.expect == Some(pos) {
            run.expect = None;
        }
        run.stage = break_stage(bot, s, pos, state, aim, here);
        return true;
    }
    if let Some((cell, want, aim)) = found.usable {
        if run.expect == Some(cell) {
            run.expect = None;
        }
        let turn = roll_range(s.range(setting::TURN));
        let need = state_at(bot, cell)
            .and_then(|w| place::use_clicks(w, want))
            .unwrap_or(1);
        run.stage = Stage::Use {
            cell,
            want,
            aim,
            turn,
            wait_until: here.now + delay_ticks(s),
            give_up_at: here.now + turn_ticks(180.0, turn),
            clicks: 0,
            budget: (need + USE_SPARE).min(u8::MAX as usize) as u8,
        };
        return true;
    }
    if run.refill.filling && refill(bot, run, s, stock, here, &found.cands, out) {
        return false;
    }
    match found.clicks {
        Clicks::Ready(clicks) => {
            if clicks.iter().any(|c| Some(c.0) == run.expect) {
                run.expect = None;
            }
            let bucket = clicks.first().is_some_and(|c| is_bucket(c.2));
            if fast && !bucket {
                let blocks: Vec<_> = clicks.into_iter().filter(|c| !is_bucket(c.2)).collect();
                if fast_place(bot, shared, run, blocks, here) > 0 {
                    run.fast_at = here.now;
                }
                return false;
            }
            if let Some((cell, want, item, click, air)) = clicks.into_iter().next() {
                let fragile = sensitive(&world.read(), item, &click, 90.0, 0.35);
                run.stage = place_stage(s, cell, want, item, &click, air, fragile, here);
                run.click = Some(click);
                run.click_eye = Some(here.eye);
                return true;
            }
            return false;
        }
        Clicks::Solving => {
            run.idle = Idle::Trying;
            return false;
        }
        Clicks::None => {}
    }

    if let Some(cell) = run.expect.take()
        && let Some(c) = found.cands.iter().find(|c| c.pos == cell)
    {
        if let Some((for_cell, spot)) = run.last_spot.take()
            && for_cell == cell
        {
            run.bad_spots.insert((cell, spot));
        }
        let why = click_why(c.want, job_item(c.job, c.want));
        if matches!(why, Why::LookUp | Why::LookDown) {
            let t = Target {
                cell,
                job: c.job,
                want: c.want,
                item: job_item(c.job, c.want),
                air: here.air,
            };
            let before = run.supports.len();
            add_support(bot, run, here, &t);
            let new = run.supports.len() > before;
            if new {
                return true;
            }
        }
        run.strike_why(cell, here.now, why);
        return true;
    }
    let boxed = found
        .cands
        .iter()
        .any(|c| c.job == Job::Place && in_player_box(c.pos, here.pos));
    if boxed
        && !here.creative.flying
        && run
            .stepped_out
            .is_none_or(|(at, t)| at != here.feet || here.now - t > UNREACHABLE_TICKS)
    {
        let to = {
            let w = world.read();
            step_out_cell(&w, &run.plan, here.feet)
        };
        if let Some(to) = to {
            run.stepped_out = Some((here.feet, here.now));
            send_route(bot, run, s, stock, QuietGoal::Block(to), Vec::new(), here);
            return false;
        }
    }
    let batch = rules::batch(&found.far, here.feet, GOAL_CELLS);
    if !batch.is_empty() {
        if !throwaway_ready(bot, run, here) {
            return false;
        }
        let goal = QuietGoal::Within {
            blocks: batch.clone(),
            range: GOAL_RANGE,
        };
        send_route(bot, run, s, stock, goal, batch, here);
        return false;
    }
    if let Some(&(c, _)) = found
        .unsolved
        .iter()
        .min_by_key(|(c, strikes)| (c.pos.y, dist2(c.pos, here.feet), *strikes))
    {
        let seen = run.loops.entry((c.pos, here.feet)).or_default();
        *seen += 1;
        if *seen > LOOP_LIMIT {
            run.loops.remove(&(c.pos, here.feet));
            run.strike_why(c.pos, here.now, spot_why(c.want, job_item(c.job, c.want)));
            return true;
        }
        let m = run.marks.get(&c.pos).copied().unwrap_or_default();
        let flies = here.creative.fly && m.no_fly_until <= here.now;
        let walks = m.no_walk_until <= here.now;
        let walk = walks && spot::walk_first(here.creative.flying, here.feet, c.pos);
        let passes = if flies && !walks {
            spot::hover_passes()
        } else {
            spot::passes(flies, walk)
        };
        let pending = layer_near(&found.cands, c.pos);
        let over = hover_point(&pending).unwrap_or([
            f64::from(c.pos.x) + 0.5,
            f64::from(c.pos.y) + 1.0,
            f64::from(c.pos.z) + 0.5,
        ]);
        let target = Target {
            cell: c.pos,
            job: c.job,
            want: c.want,
            item: job_item(c.job, c.want),
            air: here.air,
        };
        let bad: Vec<BlockPos> = run
            .bad_spots
            .iter()
            .filter(|(cell, _)| *cell == c.pos)
            .map(|(_, p)| *p)
            .collect();
        run.spot = Some(
            SpotSearch::new(target, passes, over)
                .with_holes(run.holes.keys().copied())
                .with_bad(bad.into_iter()),
        );
        run.stage = Stage::Spot;
        return true;
    }
    let hopeless: Vec<BlockPos> = found
        .cands
        .iter()
        .map(|c| c.pos)
        .filter(|p| run.hopeless.contains(p) && !run.away(*p, here.now))
        .collect();
    if !hopeless.is_empty() {
        let top = top_why(
            hopeless
                .iter()
                .map(|p| run.why.get(p).copied().unwrap_or(Why::NoSpot)),
        );
        run.idle = Idle::NoWay(hopeless.len() as u32, top);
        for p in hopeless {
            run.strike(p, here.now);
        }
        return false;
    }
    if !run.missing.is_empty() {
        run.idle = Idle::Trying;
        if refill(bot, run, s, stock, here, &found.cands, out) {
            return false;
        }
        run.stage = Stage::Waiting {
            recheck_at: here.now + WAIT_TICKS,
        };
        return false;
    }
    if !found.floating.is_empty() && !found.supported {
        if !run.settling.is_empty() {
            run.idle = Idle::Settling;
            return false;
        }
        for p in &found.floating {
            run.unsupported.insert(*p);
            run.skip_why(*p, Why::NoSupport);
        }
        return true;
    }
    if !found.cands.is_empty() {
        run.idle = Idle::Away(found.cands.len() as u32);
        if run.settling.is_empty() {
            let mut back = 0;
            for c in &found.cands {
                if let Some(m) = run.marks.get_mut(&c.pos)
                    && m.away_until > here.now
                {
                    m.away_until = here.now;
                    back += 1;
                }
            }
            return back > 0;
        }
        return false;
    }
    if !run.scan.complete() {
        run.idle = Idle::Checking;
        return false;
    }
    if !run.scan.clean() {
        if let Some(u) = run.scan.last.and_then(|p| p.nearest_unseen) {
            if here.creative.fly {
                fly_toward_unseen(bot, run, here, u);
            } else {
                send_route(
                    bot,
                    run,
                    s,
                    stock,
                    QuietGoal::Within {
                        blocks: vec![u],
                        range: UNSEEN_RANGE,
                    },
                    vec![u],
                    here,
                );
            }
        } else {
            run.idle = Idle::Checking;
        }
        return false;
    }
    if !run.retried {
        run.retried = true;
        let back = {
            let w = world.read();
            retry_skipped(&w, run, here)
        };
        if back > 0 {
            return true;
        }
    }
    if !run.finishing && s.flag(setting::SCAFFOLD) {
        run.finishing = true;
        run.scrap = std::mem::take(&mut run.scaffold);
        return !run.scrap.is_empty();
    }
    out.done = Some(Ended {
        chat: done_line(run, false),
        note: done_line(run, true),
    });
    false
}

#[allow(clippy::too_many_arguments)]
fn look_around(
    w: &World,
    run: &mut Run,
    here: &Here,
    stock: &Stock,
    mode: BreakMode,
    fast: bool,
    clicks_wanted: usize,
    plug: Option<BlockState>,
) -> Found {
    let mut all = survey(w, run, mode, plug);
    stand_holes(w, run, &mut all, stock, here.air, mode);
    let floats = |c: &Cand| floats(w, c, here.air);
    let fluids = run.plan.fluids();
    let wrong = &run.wrong;
    let phase_of = |c: &Cand| -> Option<u8> {
        if c.job != Job::Pour {
            return Some(plan::phase(c.want, c.job));
        }
        let at = |p: BlockPos| w.get_block_state(p);
        let (walls, exposed) = contained(&run.plan, c.pos, fluids, &at, &|p| wrong.is_skipped(p));
        match (walls, exposed) {
            (false, _) => None,
            (true, true) => Some(EXPOSED_PHASE),
            (true, false) => Some(plan::phase(c.want, c.job)),
        }
    };
    let filling = run.refill.filling;
    let has_item = |c: &Cand| job_item(c.job, c.want).is_none_or(|i| usable(stock, filling, i));
    let progress = |c: &Cand| {
        !floats(c) && !run.away(c.pos, here.now) && !run.hopeless.contains(&c.pos) && has_item(c)
    };
    let phases: Vec<Option<u8>> = all.iter().map(phase_of).collect();
    let pass = all
        .iter()
        .zip(&phases)
        .filter(|(c, _)| progress(*c))
        .filter_map(|(_, p)| *p)
        .min()
        .or_else(|| {
            all.iter()
                .zip(&phases)
                .filter(|(c, _)| !floats(*c))
                .filter_map(|(_, p)| *p)
                .min()
        })
        .unwrap_or(0);
    let cands: Vec<Cand> = all
        .iter()
        .zip(&phases)
        .filter(|(c, p)| **p == Some(pass) || floats(*c))
        .map(|(c, _)| *c)
        .collect();
    let brk = break_from_here(w, run, &cands, here);
    let to_use = if brk.is_none() {
        use_from_here(w, run, &cands, here)
    } else {
        None
    };
    let clicks = if brk.is_none() && to_use.is_none() {
        clicks_from_here(w, run, &cands, here, stock, fast, clicks_wanted)
    } else {
        Clicks::None
    };
    let mut far = Vec::new();
    let mut unsolved = Vec::new();
    let mut floating = Vec::new();
    let mut supported = false;
    for (c, phase) in all.iter().zip(&phases) {
        match c.job {
            Job::Break => {
                if !breakable(&mut run.breakable, c.world) {
                    run.skip_why(c.pos, Why::NotBreaking);
                    continue;
                }
            }
            Job::Use => {}
            Job::Place | Job::Pour | Job::Drain => {
                if !has_item(c) {
                    continue;
                }
                if floats(c) {
                    floating.push(c.pos);
                    continue;
                }
            }
        }
        supported = true;
        if *phase != Some(pass) {
            continue;
        }
        let m = run.marks.get(&c.pos).copied().unwrap_or_default();
        if m.away_until > here.now || run.hopeless.contains(&c.pos) {
            continue;
        }
        if in_reach(c.pos, here.eye) {
            if run.sight.tried(c.pos) {
                unsolved.push((*c, m.strikes));
            }
        } else if m.routed || here.creative.fly {
            unsolved.push((*c, m.strikes));
        } else {
            far.push((c.pos, m.strikes));
        }
    }
    Found {
        cands: all,
        brk,
        usable: to_use,
        clicks,
        far,
        unsolved,
        floating,
        supported,
    }
}

pub(super) fn near_cands(run: &Run, cands: &[Cand], here: &Here, job: Job) -> Vec<(f64, Cand)> {
    let mut near: Vec<(f64, Cand)> = cands
        .iter()
        .filter(|c| c.job == job && !run.away(c.pos, here.now) && !run.sight.tried(c.pos))
        .filter(|c| in_reach(c.pos, here.eye))
        .map(|c| (eye_d2(c.pos, here.eye), *c))
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near
}

fn use_from_here(
    w: &World,
    run: &mut Run,
    cands: &[Cand],
    here: &Here,
) -> Option<(BlockPos, BlockState, [f64; 3])> {
    for (_, c) in near_cands(run, cands, here, Job::Use) {
        match aim_at(&w.chunks, here.eye, c.pos, c.world) {
            Some(aim) => return Some((c.pos, c.want, aim)),
            None => run.sight.fail(c.pos),
        }
    }
    None
}

fn stand_holes(
    w: &World,
    run: &mut Run,
    out: &mut Vec<Cand>,
    stock: &Stock,
    air: bool,
    mode: BreakMode,
) {
    use plan::HoleKind;

    if !air {
        let targets: Vec<(BlockPos, BlockState)> = out
            .iter()
            .filter(|c| c.job == Job::Place)
            .map(|c| (c.pos, c.want))
            .collect();
        for (t, want) in targets {
            if run.no_hole.contains(&t) || run.holes.values().any(|h| h.target == t) {
                continue;
            }
            let need = *run.vertical.entry(want).or_insert_with(|| {
                stock::item_for(want)
                    .and_then(|i| place::vertical_need(&ItemStack::new(i, 1), want))
            });
            if need != Some(true) {
                continue;
            }
            let plan = run.plan.clone();
            let cache = std::cell::RefCell::new(std::mem::take(&mut run.breakable));
            let held = |p: BlockPos| run.holes.contains_key(&p);
            let may_dig = |p: BlockPos, state: BlockState| {
                mode == BreakMode::All
                    && !held(p)
                    && breakable(&mut cache.borrow_mut(), state)
                    && !crate::play::placement::has_use_interaction(state)
                    && !plan::hole_forbidden(state)
                    && [
                        (0, 0, 0),
                        (1, 0, 0),
                        (-1, 0, 0),
                        (0, 1, 0),
                        (0, -1, 0),
                        (0, 0, 1),
                        (0, 0, -1),
                    ]
                    .iter()
                    .all(|(x, y, z)| {
                        w.get_block_state(BlockPos::new(p.x + x, p.y + y, p.z + z))
                            .is_none_or(|s| !plan::pure_fluid(s) && !plan::water_source(s))
                    })
            };
            let choice =
                plan::choose_hole(t, &|p| plan.want(p), &|p| w.get_block_state(p), &may_dig);
            run.breakable = cache.into_inner();
            match choice {
                Some((h, kind)) => {
                    let original = if kind == HoleKind::Dig && plan.want(h).is_none() {
                        w.get_block_state(h)
                    } else {
                        None
                    };
                    run.holes.insert(
                        h,
                        Hole {
                            target: t,
                            kind,
                            original,
                            dug: false,
                        },
                    );
                }
                None => {
                    run.no_hole.insert(t);
                }
            }
        }
    }
    let holes: Vec<(BlockPos, Hole)> = run.holes.iter().map(|(p, h)| (*p, *h)).collect();
    for (h, mut hole) in holes {
        let Some(world) = w.get_block_state(h) else {
            continue;
        };
        let t = hole.target;
        let settled = !run.settling.iter().any(|s| s.0 == t);
        let right = run
            .plan
            .locate(t)
            .is_some_and(|(spot, _)| run.plan.is_correct(spot));
        let done = run.wrong.is_skipped(t) || (!run.wrong.contains(t) && settled && right);
        if !done {
            out.retain(|c| c.pos != h);
            if holds(world) {
                if hole.kind == HoleKind::Dig {
                    out.push(Cand {
                        pos: h,
                        want: BlockState::AIR,
                        world,
                        job: Job::Break,
                    });
                }
            } else if !hole.dug {
                hole.dug = true;
                run.holes.insert(h, hole);
            }
            continue;
        }
        match hole.original {
            Some(orig) if !holds(world) => {
                if stock::item_for(orig).is_some_and(|i| stock.has(i)) {
                    out.push(Cand {
                        pos: h,
                        want: orig,
                        world,
                        job: Job::Place,
                    });
                } else {
                    run.left_holes.push(h);
                    run.holes.remove(&h);
                }
            }
            _ => {
                run.holes.remove(&h);
            }
        }
    }
}

fn survey(w: &World, run: &mut Run, mode: BreakMode, plug: Option<BlockState>) -> Vec<Cand> {
    let mut out = Vec::new();
    let fluids = run.plan.fluids();
    let cells: Vec<BlockPos> = run.wrong.iter().collect();
    for pos in cells {
        let Some((spot, want)) = run.plan.locate(pos) else {
            run.wrong.remove(pos);
            continue;
        };
        let Some(world) = w.get_block_state(pos) else {
            continue;
        };
        if judge(world, want, mode, fluids) != Verdict::Wrong {
            run.plan.mark(spot, true);
            run.wrong.remove(pos);
            continue;
        }
        let job = job(world, want, fluids);
        if job == Job::Place && stock::item_for(want).is_none() {
            run.skip_why(pos, Why::NoItem);
            continue;
        }
        if job == Job::Drain
            && let Some(block) = plug
        {
            out.push(Cand {
                pos,
                want: block,
                world,
                job: Job::Place,
            });
            continue;
        }
        if job == Job::Break && run.supports.contains_key(&pos) {
            continue;
        }
        if job == Job::Place && plan::partner_half(want) {
            if run.wrong.is_skipped(plan::partner_base(pos, want)) {
                run.skip(pos);
            }
            continue;
        }
        out.push(Cand {
            pos,
            want,
            world,
            job,
        });
    }
    survey_supports(w, run, &mut out);
    let scrap: Vec<BlockPos> = run.scrap.iter().copied().collect();
    for pos in scrap {
        match w.get_block_state(pos) {
            Some(world) if solid(world) => {
                if !run.wrong.contains(pos) {
                    out.push(Cand {
                        pos,
                        want: BlockState::AIR,
                        world,
                        job: Job::Break,
                    });
                }
            }
            Some(_) => {
                run.scrap.remove(&pos);
            }
            None => {}
        }
    }
    out
}

fn survey_supports(w: &World, run: &mut Run, out: &mut Vec<Cand>) {
    let supports: Vec<(BlockPos, Support)> = run.supports.iter().map(|(p, s)| (*p, *s)).collect();
    for (pos, sup) in supports {
        let Some(world) = w.get_block_state(pos) else {
            continue;
        };
        if run.wrong.is_skipped(pos) {
            run.supports.remove(&pos);
            run.support_failed.insert(pos);
            continue;
        }
        if !run.wrong.contains(sup.cell) {
            run.supports.remove(&pos);
            if holds(world) {
                run.scaffold.insert(pos);
            }
            continue;
        }
        if job(world, sup.state, false) == Job::Place && !holds(world) {
            out.push(Cand {
                pos,
                want: sup.state,
                world,
                job: Job::Place,
            });
        }
    }
}

const SUPPORT_ACROSS: [f64; 3] = [0.5, 0.25, 0.75];

const SUPPORT_YAWS: [f32; 8] = [0.0, 45.0, 90.0, 135.0, 180.0, 225.0, 270.0, 315.0];
const SUPPORT_PITCHES: [f32; 4] = [30.0, 60.0, -30.0, -60.0];

#[allow(clippy::too_many_arguments)]
fn support_for(
    w: &World,
    plan: &Plan,
    cell: BlockPos,
    want: BlockState,
    item: ItemKind,
    support: BlockState,
    failed: &HashSet<BlockPos>,
) -> Option<BlockPos> {
    use azalea_core::direction::Direction;
    use azalea_core::position::Vec3;

    let held = ItemStack::new(item, 1);
    let (min_y, height) = (w.chunks.min_y(), w.chunks.height());
    let dirs = [
        Direction::East,
        Direction::West,
        Direction::South,
        Direction::North,
        Direction::Down,
        Direction::Up,
    ];
    dirs.into_iter().find_map(|d| {
        let n = cell + d.normal();
        let free = w.get_block_state(n).is_some_and(|s| !holds(s));
        if !free || failed.contains(&n) || plan.want(n).is_some_and(|s| !state_is_air(s)) {
            return None;
        }
        if !dirs
            .iter()
            .map(|e| n + e.normal())
            .any(|m| m != cell && w.get_block_state(m).is_some_and(holds))
        {
            return None;
        }
        let nv = d.normal();
        let axis = match d {
            Direction::East | Direction::West => 0,
            Direction::Up | Direction::Down => 1,
            Direction::North | Direction::South => 2,
        };
        let others: [usize; 2] = match axis {
            0 => [1, 2],
            1 => [0, 2],
            _ => [0, 1],
        };
        let base = [f64::from(cell.x), f64::from(cell.y), f64::from(cell.z)];
        let block_at = |p: BlockPos| {
            if p == n {
                Some(support)
            } else {
                w.get_block_state(p)
            }
        };
        let works = SUPPORT_ACROSS.iter().any(|&a| {
            SUPPORT_ACROSS.iter().any(|&b| {
                let mut point = [0.0; 3];
                point[axis] = base[axis] + 0.5 + f64::from([nv.x, nv.y, nv.z][axis]) * 0.5;
                point[others[0]] = base[others[0]] + a;
                point[others[1]] = base[others[1]] + b;
                let hit = BlockHitResult {
                    location: Vec3::new(point[0], point[1], point[2]),
                    miss: false,
                    direction: d.opposite(),
                    block_pos: n,
                    inside: false,
                    world_border: false,
                };
                SUPPORT_YAWS.iter().any(|&yaw| {
                    SUPPORT_PITCHES.iter().any(|&pitch| {
                        crate::play::placement::predict_placed(
                            &held, &hit, yaw, pitch, false, min_y, height, block_at,
                        )
                        .is_some_and(|p| p.pos == cell && place::placement_fits(p.state, want))
                    })
                })
            })
        });
        works.then_some(n)
    })
}

pub(super) fn hangs(want: BlockState) -> bool {
    use azalea::block::BlockTrait;
    use azalea::physics::collision::BlockWithShape;
    let id = id_of(want);
    let block = Box::<dyn BlockTrait>::from(want);
    want.is_collision_shape_empty()
        || id.contains("wall_")
        || ["face", "attachment", "hanging"]
            .iter()
            .any(|p| block.get_property(p).is_some())
}

fn support_block(bot: &Client, creative: bool) -> Option<BlockState> {
    use std::str::FromStr;
    let item =
        pathfinder::throwaway(bot).or_else(|| if creative { listed_throwaway() } else { None })?;
    azalea_registry::builtin::BlockKind::from_str(item.to_str())
        .ok()
        .map(BlockState::from)
}

pub(super) fn listed_throwaway() -> Option<ItemKind> {
    let list = &pathfinder::THROWAWAY;
    (0..list.count())
        .filter(|&i| list.enabled(i))
        .find_map(|i| <ItemKind as std::str::FromStr>::from_str(list.label(i)).ok())
}

pub(super) fn add_support(bot: &Client, run: &mut Run, here: &Here, t: &Target) -> bool {
    let (Job::Place, Some(item)) = (t.job, t.item) else {
        return false;
    };
    if here.air || run.supports.contains_key(&t.cell) || hangs(t.want) {
        return false;
    }
    if let Some((&at, sup)) = run.supports.iter().find(|(_, s)| s.cell == t.cell) {
        let down = bot
            .world()
            .ok()
            .is_some_and(|w| w.read().get_block_state(at).is_some_and(|s| s == sup.state));
        if down {
            return false;
        }
        run.marks(t.cell).away_until = here.now + SUPPORT_WAIT;
        return true;
    }
    let Some(block) = support_block(bot, here.creative.on) else {
        return false;
    };
    let Ok(world) = bot.world() else {
        return false;
    };
    let at = {
        let w = world.read();
        let mut avoid = run.support_failed.clone();
        for h in run.holes.keys() {
            avoid.insert(*h);
            avoid.insert(BlockPos::new(h.x, h.y + 1, h.z));
        }
        support_for(&w, &run.plan, t.cell, t.want, item, block, &avoid)
    };
    let Some(at) = at else {
        return false;
    };
    run.supports.insert(
        at,
        Support {
            state: block,
            cell: t.cell,
        },
    );
    run.marks(t.cell).away_until = here.now + SUPPORT_WAIT;
    true
}

fn retry_skipped(w: &World, run: &mut Run, here: &Here) -> usize {
    let plan = run.plan.clone();
    let fluids = plan.fluids();
    let cells = run.wrong.take_skipped(|p| {
        let (Some(want), Some(world)) = (plan.want(p), w.get_block_state(p)) else {
            return false;
        };
        let job = job(world, want, fluids);
        matches!(job, Job::Break | Job::Use | Job::Drain) || here.air || has_support(w, p)
    });
    for p in &cells {
        run.marks.remove(p);
        run.unsupported.remove(p);
        run.hopeless.remove(p);
        run.wrong.insert(*p, here.feet);
    }
    cells.len()
}

fn clicks_from_here(
    w: &World,
    run: &mut Run,
    cands: &[Cand],
    here: &Here,
    stock: &Stock,
    fast: bool,
    wanted: usize,
) -> Clicks {
    let mut live: Vec<(Cand, ItemKind)> = Vec::new();
    for c in cands
        .iter()
        .filter(|c| matches!(c.job, Job::Place | Job::Pour | Job::Drain))
    {
        let Some(item) = job_item(c.job, c.want).filter(|i| usable(stock, run.refill.filling, *i))
        else {
            continue;
        };
        if run.away(c.pos, here.now)
            || !in_reach(c.pos, here.eye)
            || run.sight.tried(c.pos)
            || floats(w, c, here.air)
        {
            continue;
        }
        if run
            .marks
            .get(&c.pos)
            .is_some_and(|m| m.places >= PLACE_TRIES)
        {
            run.skip_why(c.pos, Why::Refused);
            continue;
        }
        live.push((*c, item));
    }
    let mut unknown: Vec<(Cand, ItemKind)> = live
        .iter()
        .filter(|(c, _)| !run.sight.known(c.pos))
        .copied()
        .collect();
    unknown.sort_by_key(|(c, _)| (c.pos.y, dist2(c.pos, here.feet)));
    for (c, item) in unknown.into_iter().take(SOLVES_PER_TICK) {
        let t = Target {
            cell: c.pos,
            job: c.job,
            want: c.want,
            item: Some(item),
            air: here.air,
        };
        match clicks_at(w, &t, here.eye, !fast || c.job != Job::Place) {
            Reach::Clicks(clicks, true) => run.sight.solved_air(c.pos, clicks),
            Reach::Clicks(clicks, false) => run.sight.solved(c.pos, clicks),
            _other => {
                if matches!(_other, Reach::Lava) {
                    run.why.insert(c.pos, Why::Lava);
                }
                run.sight.fail(c.pos);
            }
        }
    }
    live.retain(|(c, _)| !run.sight.tried(c.pos));
    let Some(layer) = live.iter().map(|(c, _)| c.pos.y).min() else {
        return Clicks::None;
    };
    live.retain(|(c, _)| c.pos.y == layer);
    if live.iter().any(|(c, _)| !run.sight.known(c.pos)) {
        return Clicks::Solving;
    }
    Clicks::Ready(order(run, &live, here, fast, wanted))
}

fn usable(stock: &Stock, filling: bool, item: ItemKind) -> bool {
    stock.has(item) && !(filling && item == ItemKind::WaterBucket)
}

#[derive(Debug)]
pub(in crate::modules) enum Reach {
    Clicks(Vec<Click>, bool),
    NoItem,
    PlayerBox,
    TooFar(f64),
    Gravity,
    NoClick,
    Lava,
}

const LAVA_RUN: i32 = 3;

const LAVA_DROP: i32 = 4;

pub(super) fn lava_safe(cell: BlockPos, feet: [f64; 3]) -> bool {
    let (lo, hi) = player_box(feet);
    let zone_lo = [
        f64::from(cell.x - LAVA_RUN),
        f64::from(cell.y - LAVA_DROP),
        f64::from(cell.z - LAVA_RUN),
    ];
    let zone_hi = [
        f64::from(cell.x + 1 + LAVA_RUN),
        f64::from(cell.y + 1),
        f64::from(cell.z + 1 + LAVA_RUN),
    ];
    !(0..3).all(|i| lo[i] < zone_hi[i] && hi[i] > zone_lo[i])
}

pub(super) fn clicks_at(w: &World, t: &Target, eye: [f64; 3], visible: bool) -> Reach {
    let Some(item) = t.item else {
        return Reach::NoItem;
    };
    if in_player_box(t.cell, [eye[0], eye[1] - EYE, eye[2]]) {
        return Reach::PlayerBox;
    }
    if !in_reach(t.cell, eye) {
        return Reach::TooFar(eye_d2(t.cell, eye).sqrt());
    }
    if falls(t.want)
        && !w
            .get_block_state(BlockPos::new(t.cell.x, t.cell.y - 1, t.cell.z))
            .is_some_and(holds)
    {
        return Reach::Gravity;
    }
    let want = Want {
        cell: t.cell,
        state: Some(t.want),
    };
    match t.job {
        Job::Pour => {
            if item == ItemKind::LavaBucket && !lava_safe(t.cell, [eye[0], eye[1] - EYE, eye[2]]) {
                return Reach::Lava;
            }
            let clicks = place::bucket::pour_candidates(w, eye, CLICK_REACH, item, &want, true);
            return if clicks.is_empty() {
                Reach::NoClick
            } else {
                Reach::Clicks(clicks, false)
            };
        }
        Job::Drain => {
            let clicks = place::bucket::drain_candidates(w, eye, CLICK_REACH, t.cell);
            return if clicks.is_empty() {
                Reach::NoClick
            } else {
                Reach::Clicks(clicks, false)
            };
        }
        Job::Place | Job::Break | Job::Use => {}
    }
    let held = ItemStack::new(item, 1);
    let real: Vec<Click> = place::candidates(w, eye, CLICK_REACH, &held, &want, visible)
        .into_iter()
        .filter(|k| !k.sneak)
        .collect();
    let real = prefer_steady(w, item, real);
    if !real.is_empty() {
        return Reach::Clicks(real, false);
    }
    if t.air {
        let air = prefer_steady(
            w,
            item,
            place::air_candidates(w, eye, CLICK_REACH, &held, &want),
        );
        if !air.is_empty() {
            return Reach::Clicks(air, true);
        }
    }
    Reach::NoClick
}

fn order(
    run: &Run,
    live: &[(Cand, ItemKind)],
    here: &Here,
    fast: bool,
    wanted: usize,
) -> Vec<(BlockPos, BlockState, ItemKind, Click, bool)> {
    let mut left: Vec<(Cand, ItemKind, &[Click], bool)> = live
        .iter()
        .filter_map(|(c, item)| {
            Some((*c, *item, run.sight.clicks(c.pos)?, run.sight.is_air(c.pos)))
        })
        .collect();
    let mut look = here.look;
    let mut held = here.held;
    let mut out = Vec::new();
    while out.len() < wanted && !left.is_empty() {
        let choices: Vec<Choice> = left
            .iter()
            .enumerate()
            .map(|(i, (c, item, clicks, air))| {
                let hides = !fast
                    && left
                        .iter()
                        .enumerate()
                        .any(|(j, (_, _, other, other_air))| {
                            j != i && !other_air && covers(c.pos, here.eye, other)
                        });
                Choice {
                    y: c.pos.y,
                    air: *air,
                    covers: hides,
                    held: held == Some(*item),
                    angle: least_turn(clicks, look).map_or(f32::MAX, |(_, a)| a),
                }
            })
            .collect();
        let Some(i) = pick(&choices) else {
            break;
        };
        let (c, item, clicks, air) = left.swap_remove(i);
        let Some((click, _)) = least_turn(clicks, look) else {
            continue;
        };
        look = click.look;
        held = Some(item);
        out.push((c.pos, c.want, item, click.clone(), air));
    }
    out
}

fn layer_near(cands: &[Cand], cell: BlockPos) -> Vec<BlockPos> {
    cands
        .iter()
        .map(|c| c.pos)
        .filter(|p| {
            p.y == cell.y
                && (p.x - cell.x).abs() <= LAYER_NEAR
                && (p.z - cell.z).abs() <= LAYER_NEAR
        })
        .collect()
}

pub(super) fn in_reach(p: BlockPos, eye: [f64; 3]) -> bool {
    eye_d2(p, eye) <= (REACH + HALF_DIAG) * (REACH + HALF_DIAG)
}

fn gravity_ok(w: &World, c: &Cand) -> bool {
    !falls(c.want)
        || w.get_block_state(BlockPos::new(c.pos.x, c.pos.y - 1, c.pos.z))
            .is_some_and(holds)
}

fn floats(w: &World, c: &Cand, air: bool) -> bool {
    match c.job {
        Job::Place => !gravity_ok(w, c) || (!air && !has_support(w, c.pos)),
        Job::Pour => source(c.want) && !has_support(w, c.pos),
        _ => false,
    }
}

fn has_support(w: &World, cell: BlockPos) -> bool {
    [
        (1, 0, 0),
        (-1, 0, 0),
        (0, 1, 0),
        (0, -1, 0),
        (0, 0, 1),
        (0, 0, -1),
    ]
    .iter()
    .any(|&(x, y, z)| {
        w.get_block_state(BlockPos::new(cell.x + x, cell.y + y, cell.z + z))
            .is_some_and(holds)
    })
}

#[inline]
fn player_box(feet: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [feet[0] - 0.3, feet[1], feet[2] - 0.3],
        [feet[0] + 0.3, feet[1] + 1.8, feet[2] + 0.3],
    )
}

pub(super) fn in_player_box(cell: BlockPos, pos: [f64; 3]) -> bool {
    let (lo, hi) = player_box(pos);
    let c = [f64::from(cell.x), f64::from(cell.y), f64::from(cell.z)];
    (0..3).all(|i| lo[i] < c[i] + 1.0 && hi[i] > c[i])
}
