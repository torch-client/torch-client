use super::*;

pub(super) fn break_from_here(
    w: &World,
    run: &mut Run,
    cands: &[Cand],
    here: &Here,
) -> Option<(BlockPos, BlockState, [f64; 3])> {
    for (_, c) in near_cands(run, cands, here, Job::Break) {
        if !breakable(&mut run.breakable, c.world)
            || run
                .marks
                .get(&c.pos)
                .is_some_and(|m| m.breaks >= BREAK_TRIES)
        {
            run.skip_why(c.pos, Why::NotBreaking);
            continue;
        }
        if c.pos.x == here.feet.x && c.pos.z == here.feet.z && c.pos.y < here.feet.y {
            run.sight.fail(c.pos);
            continue;
        }
        match aim_at(&w.chunks, here.eye, c.pos, c.world) {
            Some(aim) => return Some((c.pos, c.world, aim)),
            None => run.sight.fail(c.pos),
        }
    }
    None
}

pub(super) fn break_stage(
    bot: &Client,
    s: &Store,
    pos: BlockPos,
    state: BlockState,
    aim: [f64; 3],
    here: &Here,
) -> Stage {
    let tool = if here.creative.on {
        creative_tool(bot, here.slot)
    } else {
        best_tool(bot, state)
    };
    Stage::Break {
        pos,
        aim,
        arm_at: here.now + delay_ticks(s),
        stall_at: here.now + STALL_TICKS,
        turn: roll_range(s.range(setting::TURN)),
        tool,
    }
}

pub(super) fn break_step(
    bot: &Client,
    run: &mut Run,
    hit: Option<&BlockHitResult>,
    here: &Here,
    out: &mut Out,
) -> bool {
    let Stage::Break {
        pos: t,
        aim,
        arm_at,
        stall_at,
        turn,
        tool,
    } = run.stage
    else {
        return false;
    };
    if !present(bot, t) {
        run.worked(here.now);
        let settings = run.spot_settings;
        forget_hopeless(run, &[t], settings, false);
        run.broken += 1;
        run.stalls = 0;
        run.marks(t).breaks += 1;
        run.scrap.remove(&t);
        run.settling
            .push((t, Expect::Gone, here.now + SETTLE_TICKS));
        run.loops.clear();
        run.sight.reset();
        run.stage = Stage::Choose;
        return true;
    }
    let ready = select_tool(bot, tool);
    out.look = Some(CameraAim { aim, turn });
    out.attack = ready && hit.is_some_and(|h| h.block_pos == t) && here.now >= arm_at;
    if progressing(bot, t) || held_up(bot, hit) {
        run.stage = Stage::Break {
            pos: t,
            aim,
            arm_at,
            stall_at: here.now + STALL_TICKS,
            turn,
            tool,
        };
    } else if here.now >= stall_at {
        out.attack = false;
        out.look = None;
        run.skip_why(t, Why::NotBreaking);
        run.stalls += 1;
        if run.stalls >= MAX_STALLS {
            out.lines.push(
                "AutoBuild paused: blocks are not breaking; resume from the menu".to_string(),
            );
            run.hold("Blocks are not breaking");
        }
        run.stage = Stage::Choose;
    }
    false
}
