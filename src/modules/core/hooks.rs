use azalea::Client;

use crate::modules::turn::{self, Shape};
use crate::modules::{
    aim_assist, anti_afk, auto_anchor, auto_bow, auto_breed, auto_cart, auto_clutch, auto_dodge,
    auto_dtap, auto_mace, auto_mine, auto_potion, auto_shield, auto_totem, auto_w_tap, auto_walk,
    auto_web, auto_wind_charge, builder, crystal_aura, crystal_macro, elytra_fly, escape_web,
    farmer, hands, kill_aura, ore_miner, pathfinder, pearl_catch, safe_anchor, scaffold, sneak,
    spacing, spear_kill, sprint_reset, villager_roller,
};
use crate::session::{SharedMutex, SharedState};

pub fn shapes_look() -> bool {
    aim_assist::enabled() || drives_look()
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
        || auto_potion::drives_camera()
        || escape_web::drives_camera()
        || auto_clutch::drives_camera()
        || pathfinder::drives_camera()
        || ore_miner::drives_camera()
        || builder::drives_camera()
        || farmer::drives_camera()
        || villager_roller::drives_camera()
        || auto_breed::drives_camera()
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
            Shape::Capped,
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
            auto_potion::drives_camera(),
            s.session.auto_potion,
            Shape::Capped,
        ),
        (
            escape_web::drives_camera(),
            s.session.escape_web,
            Shape::Capped,
        ),
        (
            auto_clutch::drives_camera(),
            s.session.auto_clutch,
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
        (
            auto_breed::drives_camera(),
            s.session.auto_breed,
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
        Some(a) if on => turn::look_toward(s, yaw, pitch, dt, d, a.aim, a.turn, shape),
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
        || crate::modules::flight::no_sneak()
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
    if flags & crate::session::MOVE_SNEAK != 0 && crate::modules::flight::no_sneak() {
        flags = flags & !crate::session::MOVE_SNEAK | crate::session::MOVE_DESCEND;
    }
    flags
}

pub fn auto_jump(option: bool) -> bool {
    option || auto_walk::auto_jump()
}

pub fn script_flags(base: u8) -> u8 {
    #[cfg(lua_mods)]
    return (base | crate::modules::script::moves()) & !crate::modules::script::releases();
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
    let (yaw, pitch, hand) = sent_look_aims(bot, shared, yaw, pitch, flags);
    let held = flags;
    let hand = hand | anti_afk::keys();
    let mut flags = hand;
    if spacing::enabled() {
        flags = spacing::keys(bot, shared, yaw, held, flags);
    }
    if auto_mace::enabled() {
        flags = auto_mace::keys(bot, shared, yaw, held, flags);
    }
    if sprint_reset::enabled() {
        flags = sprint_reset::keys(bot, shared, yaw, flags);
    }
    flags = auto_w_tap::keys(bot, flags);
    if auto_mace::drops_sprint() {
        flags &= !(crate::session::MOVE_FORWARD | crate::session::MOVE_SPRINT);
    }
    if auto_dodge::enabled()
        && let Some(keys) = auto_dodge::keys(bot, shared, yaw, hand)
    {
        flags = keys;
    }
    if auto_cart::standing() || auto_totem::standing() || auto_potion::standing() {
        use crate::session::{
            MOVE_BACK, MOVE_FORWARD, MOVE_JUMP, MOVE_LEFT, MOVE_RIGHT, MOVE_SPRINT,
        };
        flags &= !(MOVE_FORWARD | MOVE_BACK | MOVE_LEFT | MOVE_RIGHT | MOVE_JUMP | MOVE_SPRINT);
    }
    (yaw, pitch, flags)
}

type Steer = fn(&Client, f32, f32, u8) -> Option<(f32, f32, u8)>;

const STEERS: [(fn() -> bool, Steer); 16] = [
    (auto_clutch::enabled, auto_clutch::steer),
    (auto_potion::enabled, auto_potion::steer),
    (auto_shield::enabled, auto_shield::steer),
    (auto_dodge::enabled, auto_dodge::steer),
    (auto_wind_charge::enabled, auto_wind_charge::steer),
    (pearl_catch::enabled, pearl_catch::steer),
    (escape_web::enabled, escape_web::steer),
    (auto_dtap::enabled, auto_dtap::steer),
    (crystal_aura::enabled, crystal_aura::steer),
    (auto_anchor::enabled, auto_anchor::steer),
    (auto_cart::enabled, auto_cart::steer),
    (safe_anchor::enabled, safe_anchor::steer),
    (auto_web::enabled, auto_web::steer),
    (crystal_macro::enabled, crystal_macro::steer),
    (spear_kill::enabled, spear_kill::steer),
    (kill_aura::enabled, kill_aura::steer),
];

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
    if let Some(sent) = holder_look(bot, yaw, pitch, flags) {
        return sent;
    }
    for (enabled, steer) in STEERS {
        if enabled()
            && let Some(sent) = steer(bot, yaw, pitch, flags)
        {
            return sent;
        }
    }
    let sent = if auto_mace::enabled() {
        auto_mace::steer(bot, yaw, pitch, flags)
    } else {
        (yaw, pitch, flags)
    };
    if anti_afk::steers() && (sent.0, sent.1) == (yaw, pitch) {
        return anti_afk::steer(bot, yaw, pitch, sent.2);
    }
    sent
}

fn holder_look(bot: &Client, yaw: f32, pitch: f32, flags: u8) -> Option<(f32, f32, u8)> {
    use hands::Owner;
    let steer = match hands::holder(crate::client::tracking::client_ticks())? {
        Owner::Clutch => auto_clutch::steer,
        Owner::Potion => auto_potion::steer,
        Owner::Shield => auto_shield::steer,
        Owner::Dodge => auto_dodge::steer,
        Owner::EscapeWeb => escape_web::steer,
        Owner::Pearl => pearl_catch::steer,
        Owner::WindCharge => auto_wind_charge::steer,
        Owner::Dtap => auto_dtap::steer,
        Owner::SafeAnchor => safe_anchor::steer,
        Owner::Crystal => crystal_aura::steer,
        Owner::Anchor => auto_anchor::steer,
        Owner::Cart => auto_cart::steer,
        Owner::Spear => spear_kill::steer,
        Owner::Web => auto_web::steer,
        Owner::Mace => return Some(auto_mace::steer(bot, yaw, pitch, flags)),
        Owner::ElytraSwap | Owner::FastElytra | Owner::Eat | Owner::Aura => return None,
    };
    steer(bot, yaw, pitch, flags)
}
