use super::*;

pub(super) fn nudge_tick(run: &mut Run, here: &Here, out: &mut Out) -> bool {
    use crate::session::MOVE_SNEAK;

    let Some(mut n) = run.nudge else {
        return false;
    };
    let on_the_way = matches!(
        run.stage,
        Stage::Travel { .. } | Stage::Fly { .. } | Stage::Spot
    );
    let other_cell = match run.stage {
        Stage::Place { cell, .. } | Stage::Use { cell, .. } => cell != n.cell,
        Stage::Break { pos, .. } => pos != n.cell,
        _ => false,
    };
    if !run.wrong.contains(n.cell)
        || other_cell
        || here.creative.flying
        || (here.feet != n.stand && !on_the_way)
    {
        run.nudge = None;
        return false;
    }
    if here.feet != n.stand || on_the_way {
        return false;
    }
    let sneak = if n.sneak { MOVE_SNEAK } else { 0 };
    out.keys |= sneak;
    if n.there {
        return false;
    }
    let started = *n.started.get_or_insert(here.now);
    let (dx, dz) = (n.feet[0] - here.pos[0], n.feet[1] - here.pos[2]);
    let close = (dx * dx + dz * dz).sqrt() <= NUDGE_CLOSE;
    if close || here.now - started > NUDGE_TICKS {
        n.there = true;
        run.nudge = Some(n);
        run.sight.forget(n.cell);
        return false;
    }
    out.keys |= sent::keys_toward(dx, dz, here.look.yaw).unwrap_or(0);
    run.nudge = Some(n);
    true
}

pub(super) fn send_route(
    bot: &Client,
    run: &mut Run,
    s: &Store,
    stock: &Stock,
    goal: QuietGoal,
    cells: Vec<BlockPos>,
    here: &Here,
) {
    let rules: Arc<dyn PlaceRules> = Arc::new(Rules::new(
        run.plan.clone(),
        stock.clone(),
        pathfinder::throwaway(bot).is_some(),
    ));
    let opts = QuietOpts {
        parkour: false,
        mining: s.flag(setting::DIG),
        placing: Some(rules),
    };
    run.batch = cells;
    pathfinder::goto_quiet(bot, goal, opts);
    run.stage = Stage::Travel {
        idle_at: here.now + TRAVEL_IDLE,
        at: here.feet,
    };
}

pub(super) fn spot_step(
    bot: &Client,
    run: &mut Run,
    s: &Store,
    stock: &Stock,
    here: &Here,
    out: &mut Out,
) -> bool {
    let Some(mut search) = run.spot.take() else {
        run.stage = Stage::Choose;
        return true;
    };
    let cell = search.cell();
    let refilling = run.refill.source == Some(cell);
    if !refilling
        && !run.wrong.contains(cell)
        && !run.scrap.contains(&cell)
        && !run.supports.contains_key(&cell)
    {
        run.stage = Stage::Choose;
        return true;
    }
    if !here.creative.fly && !throwaway_ready(bot, run, here) {
        run.spot = Some(search);
        return false;
    }
    let throwaway = pathfinder::throwaway(bot).is_some();
    let Ok(world) = bot.world() else {
        run.spot = Some(search);
        return false;
    };
    let found = {
        let w = world.read();
        search.step(&w, &run.plan, stock, throwaway, here.feet)
    };
    if let Spot::Found(p) = &found {
        run.last_spot = Some((cell, *p));
    }
    if let (Spot::Found(p), Some((feet, sneak))) = (&found, search.flush) {
        run.nudge = Some(Nudge {
            cell,
            stand: *p,
            feet,
            sneak,
            started: None,
            there: false,
        });
        if here.feet == *p {
            run.expect = Some(cell);
            run.stage = Stage::Choose;
            return false;
        }
    }
    match found {
        Spot::Pending => {
            run.spot = Some(search);
            false
        }
        Spot::Found(p) if here.creative.fly && !search.walking() => {
            run.expect = Some(cell);
            take_off(bot, run, here, p, cell, Some(search.target), out);
            false
        }
        Spot::Found(p) if here.creative.flying && search.standing() => {
            run.expect = Some(cell);
            take_off(bot, run, here, p, cell, Some(search.target), out);
            run.fly.landing = true;
            false
        }
        Spot::Found(_) if here.creative.flying => {
            if run
                .fly
                .landed_at
                .is_none_or(|t| here.now - t >= FLY_START_TICKS)
            {
                out.toggle_fly = true;
                run.fly.landed_at = Some(here.now);
                run.fly.hold = None;
            }
            run.stage = Stage::Choose;
            false
        }
        Spot::Found(p) => {
            run.expect = Some(cell);
            send_route(bot, run, s, stock, QuietGoal::Block(p), vec![cell], here);
            false
        }
        Spot::None if refilling => {
            run.refill.bad.insert(cell);
            run.refill.source = None;
            run.stage = Stage::Choose;
            true
        }
        Spot::None => {
            if !add_support(bot, run, here, &search.target) {
                run.hopeless.insert(cell);
                if run.why.get(&cell) != Some(&Why::Lava) {
                    run.why
                        .insert(cell, spot_why(search.target.want, search.target.item));
                }
                let others = run
                    .wrong
                    .iter()
                    .any(|p| p != cell && !run.away(p, here.now) && !run.hopeless.contains(&p));
                if !others {
                    run.strike(cell, here.now);
                }
            }
            run.stage = Stage::Choose;
            true
        }
    }
}

const STEP_OUT: i32 = 3;

pub(super) fn step_out_cell(w: &World, plan: &Plan, feet: BlockPos) -> Option<BlockPos> {
    let pending = |c: BlockPos| {
        plan.want(c)
            .is_some_and(|want| !state_is_air(want) && w.get_block_state(c) != Some(want))
    };
    let mut best: Option<(i64, BlockPos)> = None;
    for dy in -1..=1 {
        for dz in -STEP_OUT..=STEP_OUT {
            for dx in -STEP_OUT..=STEP_OUT {
                let p = BlockPos::new(feet.x + dx, feet.y + dy, feet.z + dz);
                let head = BlockPos::new(p.x, p.y + 1, p.z);
                let floor = BlockPos::new(p.x, p.y - 1, p.z);
                let open = |c: BlockPos| w.get_block_state(c).is_some_and(is_block_state_passable);
                if p == feet || !open(p) || !open(head) || pending(p) || pending(head) {
                    continue;
                }
                if !w
                    .get_block_state(floor)
                    .is_some_and(is_block_state_standable)
                {
                    continue;
                }
                let d = dist2(p, feet);
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, p));
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

fn route_failed(run: &mut Run, here: &Here) {
    for pos in std::mem::take(&mut run.batch) {
        let m = run.marks(pos);
        let flies = here.creative.fly && m.no_fly_until <= here.now;
        if flies && m.no_walk_until <= here.now {
            m.no_walk_until = here.now + UNREACHABLE_TICKS;
            m.routed = true;
        } else {
            run.strike_why(pos, here.now, Why::NoRoute);
        }
    }
    run.expect = None;
}

pub(super) fn travel_step(
    bot: &Client,
    run: &mut Run,
    here: &Here,
    idle_at: i64,
    at: BlockPos,
) -> bool {
    match pathfinder::travel_status() {
        Travel::Arrived => {
            for pos in std::mem::take(&mut run.batch) {
                run.marks(pos).routed = true;
            }
            run.stage = Stage::Choose;
            run.nudge.is_none_or(|n| n.there)
        }
        Travel::Failed => {
            route_failed(run, here);
            run.stage = Stage::Choose;
            false
        }
        Travel::Going | Travel::Idle => {
            match pathfinder::route_watch(bot, here.now, idle_at, at, here.feet) {
                Some((idle_at, at)) => run.stage = Stage::Travel { idle_at, at },
                None => {
                    let nearest = run
                        .batch
                        .iter()
                        .copied()
                        .min_by_key(|p| dist2(*p, here.feet));
                    run.batch = nearest.into_iter().collect();
                    route_failed(run, here);
                    run.stage = Stage::Choose;
                }
            }
            false
        }
    }
}

fn take_off(
    bot: &Client,
    run: &mut Run,
    here: &Here,
    to: BlockPos,
    cell: BlockPos,
    goal: Option<Target>,
    out: &mut Out,
) {
    if run.fly.user_was_flying.is_none() {
        run.fly.user_was_flying = Some(here.creative.flying);
    }
    let Ok(world) = bot.world() else {
        return;
    };
    {
        let w = world.read();
        let passable = |p: BlockPos| w.get_block_state(p).is_some_and(is_block_state_passable);
        run.fly.go(here.pos, here.feet, to, &passable);
    }
    run.batch = vec![cell];
    run.fly.goal = goal;
    run.fly.tight = false;
    run.fly.hold = None;
    run.fly.landing = false;
    run.stage = Stage::Fly {
        watch: fly::Watch::new(f64::INFINITY, here.now, FLY_IDLE),
    };
    fly_start(run, here, out);
}

fn fly_start(run: &mut Run, here: &Here, out: &mut Out) -> bool {
    if here.creative.flying {
        if run.fly.toggled_at.take().is_some() {}
        return true;
    }
    match run.fly.toggled_at {
        Some(at) if here.now - at < FLY_START_TICKS => {}
        Some(_) => {
            run.fly.refused = true;
            run.fly.clear();
        }
        None => {
            out.toggle_fly = true;
            run.fly.toggled_at = Some(here.now);
        }
    }
    false
}

pub(super) fn fly_step(
    bot: &Client,
    run: &mut Run,
    here: &Here,
    watch: fly::Watch,
    out: &mut Out,
) -> bool {
    if !here.creative.on || run.fly.refused {
        run.fly.clear();
        run.stage = Stage::Choose;
        return true;
    }
    if run.fly.landing && !here.creative.flying {
        run.fly.clear();
        run.batch.clear();
        run.stage = Stage::Choose;
        return true;
    }
    if !fly_start(run, here, out) {
        if run.fly.refused {
            run.stage = Stage::Choose;
            return true;
        }
        return false;
    }
    if goal_in_reach(bot, run, here) {
        if let Some(cell) = run.fly.goal.as_ref().map(|g| g.cell) {
            run.sight.forget(cell);
        }
        run.fly.clear();
        run.fly.hold = Some(here.pos);
        run.batch.clear();
        run.stage = Stage::Choose;
        return true;
    }
    if let Some(search) = run.fly.search.as_mut() {
        let Ok(world) = bot.world() else {
            return false;
        };
        let grid = {
            let w = world.read();
            let passable = |p: BlockPos| w.get_block_state(p).is_some_and(is_block_state_passable);
            let room = |p: BlockPos| passable(p) && passable(BlockPos::new(p.x, p.y + 1, p.z));
            let crowded = |p: BlockPos| fly::crowded(p, &passable);
            search.step(fly::NODES_PER_TICK, &room, &crowded)
        };
        match grid {
            Grid::Pending => return false,
            Grid::Found(path) => {
                run.fly.path = path;
                run.fly.search = None;
            }
            Grid::None => {
                return fly_failed(run, here);
            }
        }
    }
    let Some(&next) = run.fly.path.first() else {
        run.stage = Stage::Choose;
        return true;
    };
    let last = run.fly.path.len() == 1;
    let near = match (last, run.fly.tight) {
        (false, _) => fly::PASS,
        (true, false) => fly::ARRIVE,
        (true, true) => fly::TIGHT,
    };
    let mut p = fly::point(next);
    if run.fly.landing && last {
        p[1] -= fly::LAND_SINK;
    }
    let left = sent::distance(here.pos, p);
    let caps = match bot.world() {
        Ok(world) => {
            let w = world.read();
            let passable = |c: BlockPos| w.get_block_state(c).is_some_and(is_block_state_passable);
            let caps = fly::caps_for(here.pos, left, &passable);
            if p[1] - here.pos[1] > fly::RISE_FIRST
                && !fly::box_clear(here.pos, fly::LINE_MARGIN, &passable)
            {
                fly::Caps { h: 0.0, ..caps }
            } else {
                caps
            }
        }
        Err(_) => fly::NEAR_CAPS,
    };
    let prev = FLY_KEYS.load(Relaxed);
    let (mut keys, reached) = fly::steer(
        here.pos,
        here.vel,
        p,
        here.look.yaw,
        here.creative.speed,
        near,
        caps,
        prev,
    );
    let lip = bot.world().ok().and_then(|world| {
        use azalea::physics::collision::BlockWithShape;
        let w = world.read();
        fly::lip(here.pos, p, |c| {
            let s = w.get_block_state(c)?;
            let shape = s.collision_shape(c);
            (!shape.is_empty()).then(|| f64::from(c.y) + shape.bounds().max.y.min(1.5))
        })
    });
    if let Some(top) = lip
        && !reached
    {
        let over = [p[0], p[1].max(top + fly::BAND_LOW + 0.02), p[2]];
        keys = fly::track(
            here.pos,
            here.vel,
            over,
            here.look.yaw,
            here.creative.speed,
            fly::Caps { h: 0.0, ..caps },
            prev,
        );
    }
    if here.collided {
        run.fly_collided += 1;
        keys &= !sent::WALK_KEYS;
        if run.fly_collided >= FLY_COLLIDE_TICKS {
            run.fly_collided = 0;
            return fly_failed(run, here);
        }
    } else {
        run.fly_collided = 0;
    }
    if reached && last && !run.fly.tight && run.fly.goal.is_some() {
        run.fly.tight = true;
        run.stage = Stage::Fly {
            watch: fly::Watch::new(f64::INFINITY, here.now, FLY_IDLE),
        };
        out.keys = fly::brake(here.vel, here.look.yaw);
        return false;
    }
    if reached {
        run.fly.path.remove(0);
        if run.fly.path.is_empty() {
            run.fly.clear();
            run.fly.hold = Some(p);
            run.batch.clear();
            run.stage = Stage::Choose;
            return true;
        }
        run.stage = Stage::Fly {
            watch: fly::Watch::new(f64::INFINITY, here.now, FLY_IDLE),
        };
        return false;
    }
    out.keys = keys;
    out.look = Some(CameraAim {
        aim: [p[0], p[1] + EYE, p[2]],
        turn: fly::TURN,
    });
    let watch = match run.fly_watch {
        Some((q, kept)) if watch.best.is_infinite() && sent::distance(q, p) < 0.01 => kept,
        _ => watch,
    };
    match watch.tick(sent::distance(here.pos, p), here.now, FLY_IDLE) {
        Some(watch) => {
            run.fly_watch = Some((p, watch));
            run.stage = Stage::Fly { watch };
            false
        }
        None => fly_failed(run, here),
    }
}

fn goal_in_reach(bot: &Client, run: &Run, here: &Here) -> bool {
    let Some(goal) = run.fly.goal.as_ref() else {
        return false;
    };
    if in_player_box(goal.cell, here.pos) || !in_reach(goal.cell, here.eye) {
        return false;
    }
    let Ok(world) = bot.world() else {
        return false;
    };
    let w = world.read();
    spot::reaches_from(&w, goal, here.eye)
}

pub(super) fn fly_failed(run: &mut Run, here: &Here) -> bool {
    for pos in std::mem::take(&mut run.batch) {
        run.marks(pos).no_fly_until = here.now + UNREACHABLE_TICKS;
        if let Some((cell, spot)) = run.last_spot
            && cell == pos
        {
            run.bad_spots.insert((cell, spot));
        }
    }
    run.expect = None;
    run.fly.clear();
    run.stage = Stage::Choose;
    true
}

pub(super) fn fly_toward_unseen(bot: &Client, run: &mut Run, here: &Here, u: BlockPos) {
    let (dx, dz) = (
        f64::from(u.x) + 0.5 - here.pos[0],
        f64::from(u.z) + 0.5 - here.pos[2],
    );
    let d = (dx * dx + dz * dz).sqrt().max(1e-6);
    let hop = UNSEEN_HOP.min(d);
    let to = BlockPos::new(
        (here.pos[0] + dx / d * hop).floor() as i32,
        here.feet.y,
        (here.pos[2] + dz / d * hop).floor() as i32,
    );
    let Ok(world) = bot.world() else {
        return;
    };
    let free = {
        let w = world.read();
        let passable = |p: BlockPos| w.get_block_state(p).is_some_and(is_block_state_passable);
        fly::line_free(here.pos, fly::point(to), fly::LINE_MARGIN, &passable)
    };
    if free {
        let mut out = Out::default();
        take_off(bot, run, here, to, u, None, &mut out);
        run.fly.toggled_at = None;
    } else {
        run.idle = Idle::Checking;
    }
}

pub(super) fn land(bot: &Client, shared: &SharedMutex, run: &Run) {
    if run.fly.user_was_flying != Some(false) {
        return;
    }
    let flying = bot.component::<PlayerAbilities>().is_ok_and(|a| a.flying);
    let (Ok(pos), Ok(world)) = (bot.position(), bot.world()) else {
        return;
    };
    let feet = player_pos_to_block_pos(pos);
    let ground = {
        let w = world.read();
        ground_below(feet, LAND_DEPTH, |p| w.get_block_state(p))
    };
    if flying && ground.is_some() {
        shared.lock().unwrap().session.fly_toggle = true;
    }
}

pub(super) fn ground_below(
    feet: BlockPos,
    depth: i32,
    state_at: impl Fn(BlockPos) -> Option<BlockState>,
) -> Option<BlockPos> {
    for d in 1..=depth {
        let p = BlockPos::new(feet.x, feet.y - d, feet.z);
        let state = state_at(p)?;
        if is_block_state_standable(state) {
            return Some(p);
        }
        if !is_block_state_passable(state) {
            return None;
        }
    }
    None
}
