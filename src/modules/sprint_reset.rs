use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};

use azalea::Client;
use azalea::ecs::entity::Entity as AzEntity;
use azalea::entity::Physics;
use azalea::entity::metadata::{Health, Sprinting};

use super::registry::{Id, sprint_reset as setting};
use super::sent::{box_distance, centre, look_at};
use super::store;
use crate::session::{MOVE_BACK, MOVE_FORWARD, MOVE_SPRINT, SharedMutex};
use crate::util::mth::wrap_degrees;

const GIVE_UP: f64 = 12.0;

static TARGET: Mutex<Option<AzEntity>> = Mutex::new(None);
static FOLLOW: AtomicU32 = AtomicU32::new(0);
static RELEASE: AtomicU32 = AtomicU32::new(0);
static REPRESS: AtomicBool = AtomicBool::new(false);

pub fn enabled() -> bool {
    store().enabled(Id::SprintReset)
}

pub fn on_hit(bot: &Client, target: AzEntity) {
    let s = store();
    if !s.enabled(Id::SprintReset) {
        return;
    }
    *TARGET.lock().unwrap() = Some(target);
    FOLLOW.store((s.num(setting::FOLLOW_TIME) * 20.0).round() as u32, Relaxed);
    let sprinting = bot.component::<Sprinting>().is_ok_and(|sp| **sp);
    if sprinting && s.flag(setting::SPRINT_RESET) && !super::auto_w_tap::enabled() {
        RELEASE.store(
            s.num(setting::RELEASE_TICKS).round().max(1.0) as u32,
            Relaxed,
        );
    }
}

pub fn keys(bot: &Client, shared: &SharedMutex, yaw: f32, flags: u8) -> u8 {
    let follow = FOLLOW.load(Relaxed);
    if follow > 0 {
        FOLLOW.store(follow - 1, Relaxed);
    }

    let release = RELEASE.load(Relaxed);
    if release > 0 {
        RELEASE.store(release - 1, Relaxed);
        REPRESS.store(true, Relaxed);
        return flags & !(MOVE_FORWARD | MOVE_SPRINT);
    }

    let mut flags = flags;
    if follow > 0
        && flags & MOVE_BACK == 0
        && store().flag(setting::CLOSE_IN)
        && !super::spacing::enabled()
        && closes_in(bot, shared, yaw)
    {
        flags |= MOVE_FORWARD | MOVE_SPRINT;
    }
    if REPRESS.swap(false, Relaxed) && flags & MOVE_FORWARD != 0 {
        flags |= MOVE_SPRINT;
    }
    flags
}

fn closes_in(bot: &Client, shared: &SharedMutex, yaw: f32) -> bool {
    let Some(target) = *TARGET.lock().unwrap() else {
        return false;
    };
    if shared.lock().unwrap().screen_open {
        return false;
    }
    if !bot
        .entity_component::<Health>(target)
        .is_ok_and(|h| h.0 > 0.0)
    {
        FOLLOW.store(0, Relaxed);
        return false;
    }
    let Some((min, max)) = bot
        .entity_component::<Physics>(target)
        .ok()
        .map(|p| super::auto_web::corners(&p.bounding_box))
    else {
        FOLLOW.store(0, Relaxed);
        return false;
    };
    let Ok(eye) = bot.eye_position() else {
        return false;
    };
    let eye = [eye.x, eye.y, eye.z];
    let dist = box_distance(eye, min, max);
    if dist > GIVE_UP {
        FOLLOW.store(0, Relaxed);
        return false;
    }
    let s = store();
    if dist <= s.num(setting::CLOSE_RANGE) as f64 {
        return false;
    }
    let heading = look_at(eye, centre(min, max)).yaw;
    wrap_degrees(heading - yaw).abs() <= s.num(setting::MAX_ANGLE)
}
