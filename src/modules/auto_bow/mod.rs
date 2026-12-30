pub(super) mod course;
pub(super) mod solve;

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::Client;
use azalea::entity::metadata::FallFlying;
use azalea::entity::{LastSentPosition, LookDirection, Physics};
use azalea_inventory::ItemStack;
use azalea_inventory::components::ChargedProjectiles;
use azalea_registry::builtin::{EntityKind, ItemKind};

use self::course::{Course, Gait};
use self::solve::Shot;
use super::auto_web::corners;
use super::outline::{Box3, Outline};
use super::registry::{Id, auto_bow as setting, options};
use super::sent::{Look, box_distance, centre, cos_toward, ray_entry, sent_view, view_vector};
use super::{Edge, Phase, delay_ticks, roll_range, store};
use crate::session::{CameraAim, SharedMutex, SlotStack};
use crate::util::lead::{MOB_INTERVAL, PLAYER_INTERVAL, Track};
use crate::util::projectile::{self, ARROW, ROCKET};

options! {
    pub enum ShootMode {
        Off = "Off",
        Release = "Release",
        Full = "Full",
    }
}

const OWNER: &str = "auto_bow";

const BOX_ARGB: u32 = 0x2DFF_AA00;

const FAR: f64 = 256.0;

const OVERSHOOT: f64 = 4.0;

const UNDERSHOOT: f64 = 64.0;

const TELEPORT_WALKING: f64 = 1.0;
const TELEPORT_FLYING: f64 = 10.0;

static EDGE: Edge = Edge::new(Id::AutoBow);

static RUN: Mutex<Run> = Mutex::new(Run::IDLE);

static AIMING: AtomicBool = AtomicBool::new(false);

struct Run {
    target: Option<i32>,
    lock: i64,
    turn: f32,
    outline: Outline,
    sent: Option<(i64, [f64; 3])>,
    track: Option<Track>,
}

impl Run {
    const IDLE: Run = Run {
        target: None,
        lock: 0,
        turn: 0.0,
        outline: Outline::new(OWNER, false),
        sent: None,
        track: None,
    };

    fn follow(&mut self, t: &Target) -> Track {
        let (min, max) = t.bounds;
        let feet = [(min[0] + max[0]) * 0.5, min[1], (min[2] + max[2]) * 0.5];
        let teleport = if t.gait.floats {
            TELEPORT_FLYING
        } else {
            TELEPORT_WALKING * t.gait.interval as f64
        };
        let track = match self.track.filter(|track| track.id == t.id) {
            Some(track) => track.then_within(feet, teleport),
            None => Track::sent_every(t.gait.interval, t.id, feet),
        };
        self.track = Some(track);
        track
    }

    fn motion(&mut self, bot: &Client) -> [f64; 3] {
        let now = crate::client::tracking::client_ticks();
        let sent = bot
            .component::<LastSentPosition>()
            .ok()
            .map(|p| [p.x, p.y, p.z]);
        let last = std::mem::replace(&mut self.sent, sent.map(|p| (now, p)));
        match (last, sent) {
            (Some((tick, a)), Some(b)) if tick + 1 == now => {
                [b[0] - a[0], b[1] - a[1], b[2] - a[2]]
            }
            _ => [0.0; 3],
        }
    }
}

pub fn enabled() -> bool {
    store().enabled(Id::AutoBow)
}

pub fn drives_camera() -> bool {
    enabled() && AIMING.load(Relaxed)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Weapon {
    Bow { draw: Option<i32> },
    Crossbow { loading: bool, load: Option<Load> },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Load {
    Arrow,
    Rocket,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    Idle,
    Drawing,
    Loading { done: bool },
    Loaded,
}

impl Weapon {
    fn state(self) -> State {
        match self {
            Weapon::Bow { draw: None } => State::Idle,
            Weapon::Bow { draw: Some(_) } => State::Drawing,
            Weapon::Crossbow {
                loading: true,
                load,
            } => State::Loading {
                done: load.is_some(),
            },
            Weapon::Crossbow {
                loading: false,
                load: Some(_),
            } => State::Loaded,
            Weapon::Crossbow {
                loading: false,
                load: None,
            } => State::Idle,
        }
    }

    fn ready(self, charge: i32) -> bool {
        match self {
            Weapon::Bow { draw } => draw.is_some_and(|d| d >= charge),
            Weapon::Crossbow { loading, load } => !loading && load.is_some(),
        }
    }

    fn shot(self, eye: [f64; 3], draw: i32, me: &Me) -> Shot {
        let (flight, speed, shooter) = match self {
            Weapon::Bow { .. } => (ARROW, projectile::bow_speed(draw), me.velocity),
            Weapon::Crossbow {
                load: Some(Load::Rocket),
                ..
            } => (ROCKET, projectile::CROSSBOW_ROCKET, [0.0; 3]),
            Weapon::Crossbow { .. } => (ARROW, projectile::CROSSBOW_ARROW, [0.0; 3]),
        };
        Shot {
            flight,
            origin: flight.origin(eye),
            speed,
            shooter,
            on_ground: me.on_ground,
        }
    }

    fn has_ammo(self, bot: &Client) -> bool {
        crate::play::interaction::has_ammo(bot, matches!(self, Weapon::Crossbow { .. }))
    }
}

pub fn use_gate(bot: &Client, shared: &SharedMutex, held: bool, clicked: bool) -> (bool, bool) {
    let s = store();
    let hand = (held, clicked);
    match EDGE.poll(s) {
        Phase::Off => return hand,
        Phase::Stopped => {
            reset(shared);
            return hand;
        }
        Phase::Started => reset(shared),
        Phase::Running => {}
    }
    let mut run = RUN.lock().unwrap();
    let motion = run.motion(bot);
    let Some((me, weapon)) = me(bot, shared, motion)
        .filter(|me| !me.hands_off && !super::auto_cart::drawing())
        .and_then(|me| me.weapon.map(|w| (me, w)))
    else {
        stop(shared, &mut run);
        return hand;
    };

    let mode = s.choice(setting::SHOOT);
    let state = weapon.state();
    let engaged = matches!(
        (mode, state),
        (ShootMode::Full, _)
            | (_, State::Drawing | State::Loaded)
            | (ShootMode::Release, State::Loading { .. })
    );
    let aimable = || {
        let (range, fov) = (
            f64::from(s.num(setting::RANGE)),
            f64::from(s.num(setting::FOV)),
        );
        pick(
            bot,
            me.eye,
            me.camera,
            range,
            fov,
            s.flag(setting::THROUGH_WALLS),
            run.target,
        )
    };
    let Some(target) = engaged.then(aimable).flatten() else {
        stop(shared, &mut run);
        return decide(mode, state, false, hand, || false, || false);
    };

    if run.target != Some(target.id) {
        run.target = Some(target.id);
        run.lock = delay_ticks(s.range(setting::LOCK_DELAY));
        run.turn = roll_range(s.range(setting::TURN));
    }
    run.outline
        .show(s.flag(setting::RENDER).then_some(target.bounds), BOX_ARGB);
    let track = s.flag(setting::LEAD).then(|| run.follow(&target));
    let locked = run.lock <= 0 && track.is_none_or(|t| t.measured());
    if run.lock > 0 {
        run.lock -= 1;
    }

    let charge =
        (s.num(setting::CHARGE).round() as i32).clamp(projectile::MIN_DRAW, projectile::MAX_DRAW);
    let release = charge + 1;
    let draw = match weapon {
        Weapon::Bow { draw } => draw,
        Weapon::Crossbow { .. } => None,
    };
    let aim_draw = draw.map_or(release, |d| (d + 1).max(release));
    let shot = weapon.shot(me.eye, aim_draw, &me);
    let course = course(bot, &target, track.as_ref(), &shot);
    let met = if locked { course.meet(&shot) } else { None };
    let aim = met.as_ref().map(|m| {
        let dir = view_vector(m.look);
        CameraAim {
            aim: [
                me.eye[0] + dir[0] * FAR,
                me.eye[1] + dir[1] * FAR,
                me.eye[2] + dir[2] * FAR,
            ],
            turn: run.turn,
        }
    });
    publish(shared, aim);

    decide(
        mode,
        state,
        true,
        hand,
        || {
            weapon.ready(release)
                && met
                    .as_ref()
                    .is_some_and(|m| lands(bot, &me, &course, m.point, weapon, draw.unwrap_or(0)))
        },
        || (met.is_some() || !locked) && weapon.has_ammo(bot),
    )
}

fn course(bot: &Client, t: &Target, track: Option<&Track>, shot: &Shot) -> Course {
    let Some(track) = track.filter(|track| track.measured()) else {
        return Course::still(t.bounds);
    };
    let lag = super::auto_web::ping_ticks(bot).max(0) as usize;
    let Ok(world) = bot.world() else {
        return Course::still(t.bounds);
    };
    let w = world.read();
    Course::ahead(&w, t.bounds, t.gait, track, lag, shot)
}

fn decide(
    mode: ShootMode,
    state: State,
    aiming: bool,
    hand: (bool, bool),
    fire: impl Fn() -> bool,
    can_start: impl Fn() -> bool,
) -> (bool, bool) {
    let (held, clicked) = hand;
    match (mode, state) {
        (ShootMode::Off, _) => hand,
        (ShootMode::Release, State::Drawing) if held && fire() => (false, false),
        (ShootMode::Release, State::Loading { done: true }) if held && aiming => (false, false),
        (ShootMode::Release, State::Loaded) if aiming && (held || clicked) => (fire(), false),
        (ShootMode::Release, _) => hand,
        (ShootMode::Full, State::Drawing) => (!fire(), false),
        (ShootMode::Full, State::Loading { done }) => (!done, false),
        (ShootMode::Full, State::Loaded) if fire() => (true, false),
        (ShootMode::Full, State::Idle) if can_start() => (true, false),
        (ShootMode::Full, State::Loaded | State::Idle) => hand,
    }
}

fn aim_point(t: &Target) -> [f64; 3] {
    centre(t.bounds.0, t.bounds.1)
}

pub(super) fn inflate((min, max): Box3, m: f64) -> Box3 {
    (
        [min[0] - m, min[1] - m, min[2] - m],
        [max[0] + m, max[1] + m, max[2] + m],
    )
}

fn lands(
    bot: &Client,
    me: &Me,
    course: &Course,
    point: [f64; 3],
    weapon: Weapon,
    draw: i32,
) -> bool {
    let Some((eye, sent)) = sent_view(bot) else {
        return false;
    };
    let look = match weapon {
        Weapon::Bow { .. } => sent,
        Weapon::Crossbow { .. } => {
            let Ok(own) = bot.component::<LookDirection>().map(|l| *l) else {
                return false;
            };
            Look {
                yaw: own.y_rot(),
                pitch: own.x_rot(),
            }
        }
    };
    let shot = weapon.shot(eye, draw, me);
    let friends = if me.arrows > 1 {
        friends(bot)
    } else {
        Vec::new()
    };
    let mut good = false;
    for degrees in projectile::fan(me.arrows) {
        match first_hit(
            bot,
            &shot,
            shot.launch_turned(look, degrees),
            course,
            point,
            &friends,
        ) {
            Some(Struck::Friend) => return false,
            Some(Struck::Target) => good = true,
            None => {}
        }
    }
    good
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Struck {
    Target,
    Friend,
}

fn first_hit(
    bot: &Client,
    shot: &Shot,
    velocity: [f64; 3],
    course: &Course,
    point: [f64; 3],
    friends: &[Box3],
) -> Option<Struck> {
    let (dx, dz) = (point[0] - shot.origin[0], point[2] - shot.origin[2]);
    let distance = (dx * dx + dz * dz).sqrt().max(1e-6);
    let along =
        |p: [f64; 3]| ((p[0] - shot.origin[0]) * dx + (p[2] - shot.origin[2]) * dz) / distance;
    for (k, a, b) in shot.flight.segments(shot.origin, velocity) {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        if len < 1e-9 {
            return None;
        }
        let dir = [d[0] / len, d[1] / len, d[2] / len];
        let bounds = course.during(k);
        let entry = |b: Box3| {
            let (min, max) = inflate(b, projectile::margin(k));
            ray_entry(a, dir, len, min, max)
        };
        let hit = std::iter::once((bounds, Struck::Target))
            .chain(friends.iter().map(|&f| (f, Struck::Friend)))
            .filter_map(|(b, who)| entry(b).map(|h| (h, who)))
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let end = hit.map_or(b, |(h, _)| {
            [a[0] + dir[0] * h, a[1] + dir[1] * h, a[2] + dir[2] * h]
        });
        if !super::aim_assist::visible(bot, a, end) {
            return None;
        }
        if let Some((_, who)) = hit {
            return Some(who);
        }
        let past = friends.is_empty() && along(a) > distance + OVERSHOOT;
        if past || b[1] < bounds.0[1] - UNDERSHOOT {
            return None;
        }
    }
    None
}

fn friends(bot: &Client) -> Vec<Box3> {
    let mut out = Vec::new();
    super::nearby::each(bot, |e| {
        if e.protected() && e.health.is_some_and(|h| h > 0.0) {
            out.push(corners(&e.physics.bounding_box));
        }
    });
    out
}

fn stop(shared: &SharedMutex, run: &mut Run) {
    run.target = None;
    run.track = None;
    publish(shared, None);
    run.outline.clear();
}

fn reset(shared: &SharedMutex) {
    let mut run = RUN.lock().unwrap();
    *run = Run::IDLE;
    run.outline.reset();
    AIMING.store(false, Relaxed);
    shared.lock().unwrap().session.auto_bow = None;
}

fn publish(shared: &SharedMutex, aim: Option<CameraAim>) {
    if aim.is_none() && !AIMING.load(Relaxed) {
        return;
    }
    let mut st = shared.lock().unwrap();
    st.session.auto_bow = aim;
    AIMING.store(aim.is_some(), Relaxed);
}

pub(super) struct Target {
    pub(super) id: i32,
    pub(super) bounds: Box3,
    pub(super) gait: Gait,
}

fn gait(e: &super::nearby::Seen<'_>) -> Gait {
    use EntityKind::*;
    let flies = matches!(
        e.kind,
        Allay
            | Bat
            | Bee
            | Blaze
            | EnderDragon
            | Ghast
            | HappyGhast
            | Parrot
            | Phantom
            | Vex
            | Wither
    );
    Gait {
        on_ground: e.physics.on_ground(),
        floats: flies || e.world.get::<FallFlying>(e.entity).is_some_and(|f| f.0),
        interval: if matches!(e.kind, Player | Allay | Mannequin) {
            PLAYER_INTERVAL
        } else {
            MOB_INTERVAL
        },
    }
}

pub(super) fn pick(
    bot: &Client,
    eye: [f64; 3],
    camera: Look,
    range: f64,
    fov: f64,
    walls: bool,
    held: Option<i32>,
) -> Option<Target> {
    let cos_limit = (fov * 0.5).to_radians().cos();
    let forward = view_vector(camera);
    let mut found: Vec<(f64, Target)> = Vec::new();
    super::nearby::each(bot, |e| {
        if !e.health.is_some_and(|h| h > 0.0)
            || !super::entities::kind_enabled(e.kind)
            || e.protected()
        {
            return;
        }
        let bounds = corners(&e.physics.bounding_box);
        if box_distance(eye, bounds.0, bounds.1) > range {
            return;
        }
        match cos_toward(forward, eye, centre(bounds.0, bounds.1)) {
            Some(cos) if cos >= cos_limit => found.push((
                cos,
                Target {
                    id: e.id,
                    bounds,
                    gait: gait(&e),
                },
            )),
            _ => {}
        }
    });
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    if let Some(i) = found.iter().position(|(_, t)| Some(t.id) == held) {
        found[..=i].rotate_right(1);
    }
    found
        .into_iter()
        .map(|(_, t)| t)
        .find(|t| walls || super::aim_assist::visible(bot, eye, aim_point(t)))
}

struct Me {
    eye: [f64; 3],
    camera: Look,
    weapon: Option<Weapon>,
    arrows: usize,
    velocity: [f64; 3],
    on_ground: bool,
    hands_off: bool,
}

fn me(bot: &Client, shared: &SharedMutex, velocity: [f64; 3]) -> Option<Me> {
    let selected = bot.selected_hotbar_slot().ok()?;
    let eye = bot.eye_position().ok()?;
    let on_ground = bot.component::<Physics>().map(|p| p.on_ground()).ok()?;
    let st = shared.lock().unwrap();
    let held = st.session.hotbar.get(selected as usize);
    let weapon = held.and_then(|i| match i.item {
        "bow" => Some(Weapon::Bow {
            draw: crate::play::interaction::use_ticks(ItemKind::Bow),
        }),
        "crossbow" => Some(Weapon::Crossbow {
            loading: crate::play::interaction::use_ticks(ItemKind::Crossbow).is_some(),
            load: i
                .charged
                .then_some(if i.rocket { Load::Rocket } else { Load::Arrow }),
        }),
        _ => None,
    });
    Some(Me {
        eye: [eye.x, eye.y, eye.z],
        camera: Look::from_camera(st.camera_yaw, st.camera_pitch),
        weapon,
        arrows: held.map_or(1, charge_count),
        velocity,
        on_ground,
        hands_off: super::hands_off(&st),
    })
}

fn charge_count(stack: &SlotStack) -> usize {
    stack
        .raw
        .as_deref()
        .and_then(ItemStack::as_present)
        .and_then(|data| data.get_component::<ChargedProjectiles>())
        .map_or(1, |c| c.items.len().max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    const UP: (bool, bool) = (false, false);
    const HELD: (bool, bool) = (true, false);
    const PRESSED: (bool, bool) = (true, true);

    fn yes() -> bool {
        true
    }

    fn no() -> bool {
        false
    }

    #[test]
    fn a_crossbow_loads_then_is_loaded() {
        assert_eq!(
            Weapon::Crossbow {
                loading: false,
                load: None
            }
            .state(),
            State::Idle
        );
        assert_eq!(
            Weapon::Crossbow {
                loading: true,
                load: None
            }
            .state(),
            State::Loading { done: false }
        );
        assert_eq!(
            Weapon::Crossbow {
                loading: true,
                load: Some(Load::Arrow)
            }
            .state(),
            State::Loading { done: true }
        );
        assert_eq!(
            Weapon::Crossbow {
                loading: false,
                load: Some(Load::Rocket)
            }
            .state(),
            State::Loaded
        );
        assert!(
            !Weapon::Crossbow {
                loading: true,
                load: Some(Load::Arrow)
            }
            .ready(20)
        );
        assert!(
            Weapon::Crossbow {
                loading: false,
                load: Some(Load::Arrow)
            }
            .ready(20)
        );
        assert!(!Weapon::Bow { draw: Some(19) }.ready(20));
        assert!(Weapon::Bow { draw: Some(20) }.ready(20));
    }

    #[test]
    fn off_passes_the_hand_through() {
        for state in [
            State::Idle,
            State::Drawing,
            State::Loading { done: true },
            State::Loaded,
        ] {
            assert_eq!(
                decide(ShootMode::Off, state, true, PRESSED, yes, yes),
                PRESSED
            );
        }
    }

    #[test]
    fn release_lets_go_of_a_held_bow() {
        assert_eq!(
            decide(ShootMode::Release, State::Drawing, true, HELD, yes, yes),
            UP
        );
        assert_eq!(
            decide(ShootMode::Release, State::Drawing, true, HELD, no, yes),
            HELD
        );
        assert_eq!(
            decide(ShootMode::Release, State::Idle, true, PRESSED, yes, yes),
            PRESSED
        );
    }

    #[test]
    fn release_fires_a_held_crossbow_on_target() {
        assert_eq!(
            decide(
                ShootMode::Release,
                State::Loading { done: false },
                true,
                HELD,
                yes,
                yes
            ),
            HELD
        );
        assert_eq!(
            decide(
                ShootMode::Release,
                State::Loading { done: true },
                true,
                HELD,
                yes,
                yes
            ),
            UP
        );
        assert_eq!(
            decide(
                ShootMode::Release,
                State::Loading { done: true },
                false,
                HELD,
                no,
                yes
            ),
            HELD
        );
        assert_eq!(
            decide(ShootMode::Release, State::Loaded, true, HELD, no, yes),
            UP
        );
        assert_eq!(
            decide(ShootMode::Release, State::Loaded, true, HELD, yes, yes),
            HELD
        );
        assert_eq!(
            decide(ShootMode::Release, State::Loaded, false, PRESSED, no, yes),
            PRESSED
        );
    }

    #[test]
    fn full_draws_or_loads_and_fires() {
        assert_eq!(
            decide(ShootMode::Full, State::Idle, true, UP, no, yes),
            HELD
        );
        assert_eq!(decide(ShootMode::Full, State::Idle, true, UP, no, no), UP);
        assert_eq!(
            decide(ShootMode::Full, State::Drawing, true, UP, no, yes),
            HELD
        );
        assert_eq!(
            decide(ShootMode::Full, State::Drawing, true, UP, yes, yes),
            UP
        );
        assert_eq!(
            decide(
                ShootMode::Full,
                State::Loading { done: false },
                true,
                UP,
                no,
                yes
            ),
            HELD
        );
        assert_eq!(
            decide(
                ShootMode::Full,
                State::Loading { done: true },
                true,
                UP,
                no,
                yes
            ),
            UP
        );
        assert_eq!(
            decide(ShootMode::Full, State::Loaded, true, UP, yes, yes),
            HELD
        );
        assert_eq!(
            decide(ShootMode::Full, State::Loaded, true, UP, no, yes),
            UP
        );
    }
}
