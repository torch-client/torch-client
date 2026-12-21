use azalea::Client;

use super::turn::{self, Shape};
use super::{
    aim_assist, auto_anchor, auto_bow, auto_cart, auto_mace, auto_mine, auto_spear, auto_totem,
    auto_walk, auto_web, auto_wind_charge, builder, crystal_aura, crystal_macro, elytra_fly,
    escape_web, farmer, kill_aura, ore_miner, pathfinder, pearl_catch, safe_anchor, scaffold,
    sneak, sprint_reset, villager_roller,
};
use crate::session::{SharedMutex, SharedState};

pub fn shapes_look() -> bool {
    aim_assist::enabled()
        || auto_mine::enabled()
        || auto_mace::drives_camera()
        || kill_aura::drives_camera()
        || auto_bow::drives_camera()
        || safe_anchor::drives_camera()
        || auto_cart::drives_camera()
        || auto_web::drives_camera()
        || auto_wind_charge::drives_camera()
        || pearl_catch::drives_camera()
        || escape_web::drives_camera()
        || pathfinder::drives_camera()
        || ore_miner::drives_camera()
        || builder::drives_camera()
        || farmer::drives_camera()
        || villager_roller::drives_camera()
        || elytra_fly::drives_camera()
}

pub fn drives_look() -> bool {
    auto_mine::enabled()
        || auto_mace::drives_camera()
        || kill_aura::drives_camera()
        || auto_bow::drives_camera()
        || safe_anchor::drives_camera()
        || auto_cart::drives_camera()
        || auto_web::drives_camera()
        || auto_wind_charge::drives_camera()
        || pearl_catch::drives_camera()
        || escape_web::drives_camera()
        || pathfinder::drives_camera()
        || ore_miner::drives_camera()
        || builder::drives_camera()
        || farmer::drives_camera()
        || villager_roller::drives_camera()
        || elytra_fly::drives_camera()
        || aim_assist::pulls()
}

pub fn look_delta(
    s: &SharedState,
    yaw: f32,
    pitch: f32,
    dt: f32,
    hand: (f32, f32),
) -> ((f32, f32), (f32, f32)) {
    let aims = [
        (
            auto_mace::drives_camera(),
            s.session.auto_mace,
            Shape::Capped,
        ),
        (
            kill_aura::drives_camera(),
            s.session.kill_aura,
            Shape::Eased,
        ),
        (auto_bow::drives_camera(), s.session.auto_bow, Shape::Eased),
        (
            safe_anchor::drives_camera(),
            s.session.safe_anchor,
            Shape::Eased,
        ),
        (
            auto_cart::drives_camera(),
            s.session.auto_cart,
            Shape::Eased,
        ),
        (auto_web::drives_camera(), s.session.auto_web, Shape::Eased),
        (
            auto_wind_charge::drives_camera(),
            s.session.auto_wind_charge,
            Shape::Capped,
        ),
        (
            pearl_catch::drives_camera(),
            s.session.pearl_catch,
            Shape::Capped,
        ),
        (
            escape_web::drives_camera(),
            s.session.escape_web,
            Shape::Capped,
        ),
        (
            pathfinder::drives_camera(),
            s.session.route_look,
            Shape::Eased,
        ),
        (
            ore_miner::drives_camera(),
            s.session.ore_miner_look,
            Shape::Eased,
        ),
        (
            builder::drives_camera(),
            s.session.builder_look,
            Shape::Capped,
        ),
        (farmer::drives_camera(), s.session.farmer_look, Shape::Eased),
        (
            villager_roller::drives_camera(),
            s.session.villager_roller,
            Shape::Eased,
        ),
    ];
    let turning = aims.iter().any(|(on, aim, _)| *on && aim.is_some());
    let hand = if aim_assist::enabled() && !turning {
        aim_assist::nudge(s, yaw, pitch, dt, hand)
    } else {
        hand
    };
    let d = if auto_mine::enabled() {
        auto_mine::look_step(s, yaw, pitch, dt, hand)
    } else {
        hand
    };
    let d = aims.into_iter().fold(d, |d, (on, aim, shape)| match aim {
        Some(a) if on => turn::look_toward_by(s, yaw, pitch, dt, d, a.aim, a.turn, shape),
        _ => d,
    });
    let d = if elytra_fly::drives_camera() {
        elytra_fly::look_step(yaw, pitch, dt, d)
    } else {
        d
    };
    (d, hand)
}

pub fn shapes_movement() -> bool {
    sneak::enabled()
        || auto_mine::enabled()
        || auto_walk::enabled()
        || builder::fly_keys() != 0
        || elytra_fly::fly_keys() != 0
        || super::flight::no_sneak()
}

pub fn move_flags(s: &SharedState, keys: u8) -> u8 {
    let mut flags = keys;
    if sneak::enabled() {
        flags |= sneak::flags(s.session.flying);
    }
    if s.session.auto_mine.is_some_and(|i| i.forward) {
        flags |= crate::session::MOVE_FORWARD;
    }
    if auto_walk::enabled() {
        flags |= auto_walk::flags(s);
    }
    flags |= builder::fly_keys();
    flags |= elytra_fly::fly_keys();
    if flags & crate::session::MOVE_SNEAK != 0 && super::flight::no_sneak() {
        flags = flags & !crate::session::MOVE_SNEAK | crate::session::MOVE_DESCEND;
    }
    flags
}

pub fn auto_jump(option: bool) -> bool {
    option || auto_walk::auto_jump()
}

pub fn script_flags(base: u8) -> u8 {
    #[cfg(lua_mods)]
    return (base | super::script::moves()) & !super::script::releases();
    #[cfg(not(lua_mods))]
    base
}

pub fn sent_look(
    bot: &Client,
    shared: &SharedMutex,
    yaw: f32,
    pitch: f32,
    flags: u8,
) -> (f32, f32, u8) {
    let (yaw, pitch, mut flags) = sent_look_aims(bot, shared, yaw, pitch, flags);
    if auto_cart::standing() || auto_totem::standing() {
        use crate::session::{
            MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SPRINT,
        };
        flags &= !(MOVE_FORWARD | MOVE_BACK | MOVE_LEFT | MOVE_RIGHT | MOVE_JUMP | MOVE_SPRINT);
    }
    if sprint_reset::enabled() {
        (yaw, pitch, sprint_reset::keys(bot, shared, yaw, flags))
    } else {
        (yaw, pitch, flags)
    }
}

fn sent_look_aims(
    bot: &Client,
    shared: &SharedMutex,
    yaw: f32,
    pitch: f32,
    flags: u8,
) -> (f32, f32, u8) {
    let (look, flags) = scaffold::steer(bot, shared, yaw, pitch, flags);
    if let Some(l) = look {
        return (l.yaw, l.pitch, flags);
    }
    if auto_wind_charge::enabled()
        && let Some(sent) = auto_wind_charge::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if pearl_catch::enabled()
        && let Some(sent) = pearl_catch::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if escape_web::enabled()
        && let Some(sent) = escape_web::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if crystal_aura::enabled()
        && let Some(sent) = crystal_aura::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if auto_anchor::enabled()
        && let Some(sent) = auto_anchor::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if auto_cart::enabled()
        && let Some(sent) = auto_cart::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if safe_anchor::enabled()
        && let Some(sent) = safe_anchor::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if auto_web::enabled()
        && let Some(sent) = auto_web::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if crystal_macro::enabled()
        && let Some(sent) = crystal_macro::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if auto_spear::enabled()
        && let Some(sent) = auto_spear::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if kill_aura::enabled()
        && let Some(sent) = kill_aura::steer(bot, yaw, pitch, flags)
    {
        return sent;
    }
    if auto_mace::enabled() {
        auto_mace::steer(bot, yaw, pitch, flags)
    } else {
        (yaw, pitch, flags)
    }
}
