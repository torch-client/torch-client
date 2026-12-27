use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::inventory::Inventory;
use azalea::entity::metadata::FallFlying;
use azalea::entity::{ActiveEffects, EntityKindComponent, OnClimbable, Physics, PlayerAbilities};
use azalea_core::hit_result::HitResult;
use azalea_inventory::components::EquipmentSlot;
use azalea_registry::builtin::{EntityKind, ItemKind};

use super::feedback::Feedback;
use super::hands::{self, Owner};
use super::hotbar::Restore;
use super::registry::{Id, fast_elytra as setting};
use super::throws::Armed;
use super::{Edge, Phase, delay_ticks, store};
use crate::play::elytra::{can_glide_using, may_glide, wearing_glider};
use crate::play::interaction::{is_using_item, module_use_item};
use crate::session::{InteractionHand, MOVE_SNEAK, SharedMutex};

const TIMEOUT: i64 = 20;

static EDGE: Edge = Edge::new(Id::FastElytra);

static ASKS: AtomicBool = AtomicBool::new(false);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

struct Job {
    hand: InteractionHand,
    elytra: Option<Armed>,
    until: i64,
}

struct Run {
    job: Option<Job>,
    held: bool,
    restore: Option<Restore>,
    feedback: Feedback,
}

impl Run {
    const IDLE: Run = Run {
        job: None,
        held: false,
        restore: None,
        feedback: Feedback::NEW,
    };
}

pub fn asks() -> bool {
    ASKS.load(Relaxed)
}

pub fn use_gate(
    bot: &Client,
    shared: &SharedMutex,
    held: bool,
    clicked: bool,
    crosshair: Option<&HitResult>,
) -> (bool, bool) {
    match EDGE.poll(store()) {
        Phase::Off => return (held, clicked),
        Phase::Stopped => {
            let run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::IDLE);
            Restore::end(run.restore, bot);
            ASKS.store(false, Relaxed);
            return (held, clicked);
        }
        Phase::Started => *RUN.lock().unwrap() = Run::IDLE,
        Phase::Running => {}
    }

    let now = crate::client::tracking::client_ticks();
    let mut guard = RUN.lock().unwrap();
    let run = &mut *guard;
    run.held &= held && !clicked;
    let mut took = false;
    if run.job.is_none() && clicked {
        run.job = start(bot, shared, run, crosshair, now);
    }
    if let Some(job) = run.job.take() {
        hands::commit(Owner::FastElytra, now);
        run.job = step(bot, shared, run, job, now);
        run.held = held;
        took = true;
    }
    ASKS.store(run.job.is_some(), Relaxed);
    if !is_using_item() {
        if run.job.as_ref().is_none_or(|j| j.elytra.is_none()) {
            Restore::release(&mut run.restore, bot, now, true);
        }
    }
    if took {
        (false, false)
    } else {
        (held && !run.held, clicked)
    }
}

struct Body {
    gliding: bool,
    on_ground: bool,
    free: bool,
    glider: bool,
}

impl Body {
    fn read(bot: &Client) -> Option<Body> {
        bot.query_self::<(
            &FallFlying,
            &OnClimbable,
            &Physics,
            &PlayerAbilities,
            &Inventory,
            Option<&ActiveEffects>,
        ), _>(
            |(gliding, climbing, physics, abilities, inventory, effects)| Body {
                gliding: **gliding,
                on_ground: physics.on_ground(),
                free: may_glide(abilities, **climbing, physics, effects),
                glider: wearing_glider(inventory),
            },
        )
        .ok()
    }
}

fn start(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    crosshair: Option<&HitResult>,
    now: i64,
) -> Option<Job> {
    {
        let st = shared.lock().unwrap();
        if super::hands_off(&st) || st.move_flags & MOVE_SNEAK != 0 {
            return None;
        }
    }
    if super::freecam::active()
        || is_using_item()
        || hands::taken(Owner::FastElytra, now, hands::ANY)
    {
        return None;
    }
    let (hand, selected, elytra) = {
        let inv = bot.component::<Inventory>().ok()?;
        let menu = &inv.inventory_menu;
        let selected = inv.selected_hotbar_slot;
        let main = InteractionHand::Main.menu_slot(selected);
        let rocket = |i: usize| {
            menu.slot(i)
                .is_some_and(|st| st.kind() == ItemKind::FireworkRocket)
        };
        let hand = if rocket(main) {
            InteractionHand::Main
        } else if rocket(InteractionHand::Off.menu_slot(selected))
            && menu.slot(main).is_none_or(|st| {
                st.is_empty()
                    || super::triggerbot::is_weapon(
                        st.kind().to_str().trim_start_matches("minecraft:"),
                    )
            })
        {
            InteractionHand::Off
        } else {
            return None;
        };
        let elytra = (0..9u8).find(|&i| {
            menu.slot(InteractionHand::Main.menu_slot(i))
                .is_some_and(|st| can_glide_using(st, EquipmentSlot::Chest))
        });
        (hand, selected, elytra)
    };
    let body = Body::read(bot)?;
    if body.gliding || !body.free || has_own_use(bot, crosshair) {
        return None;
    }
    let s = store();
    let elytra = if body.glider {
        None
    } else {
        let slot = elytra.filter(|_| s.flag(setting::SWAP))?;
        let switch = delay_ticks(s.range(setting::SWITCH));
        Some(Armed::take(
            &mut run.restore,
            bot,
            selected,
            Some(slot),
            switch,
            now,
        ))
    };
    Some(Job {
        hand,
        elytra,
        until: now + super::auto_web::ping_ticks(bot) + TIMEOUT,
    })
}

fn has_own_use(bot: &Client, crosshair: Option<&HitResult>) -> bool {
    match crosshair {
        Some(HitResult::Block(hit)) if !hit.miss => bot.world().is_ok_and(|world| {
            world
                .read()
                .get_block_state(hit.block_pos)
                .is_some_and(crate::play::placement::has_use_interaction)
        }),
        Some(HitResult::Entity(hit)) => !bot
            .entity_component::<EntityKindComponent>(hit.entity)
            .is_ok_and(|k| k.0 == EntityKind::Player),
        _ => false,
    }
}

fn step(bot: &Client, shared: &SharedMutex, run: &mut Run, mut job: Job, now: i64) -> Option<Job> {
    if super::hands_off(&shared.lock().unwrap()) {
        return None;
    }
    let body = Body::read(bot)?;
    if now >= job.until || !(body.free || body.gliding) {
        if store().flag(setting::FEEDBACK) {
            run.feedback
                .event(shared, now, crate::lang::tr!("modmsg.fast_elytra.failed"));
        }
        return None;
    }
    if let Some(armed) = job.elytra {
        if armed.lost(bot) {
            return None;
        }
        if now >= armed.ready {
            armed.throw(bot, shared);
            job.elytra = None;
        }
        return Some(job);
    }
    if body.gliding && run.restore.is_none() {
        let rocket = bot.component::<Inventory>().is_ok_and(|inv| {
            inv.get_equipment(job.hand.equipment())
                .is_some_and(|st| st.kind() == ItemKind::FireworkRocket)
        });
        if rocket {
            module_use_item(bot, shared, job.hand);
        }
        return None;
    }
    if body.on_ground && body.glider {
        let _ = bot.set_jumping(true);
    }
    Some(job)
}
