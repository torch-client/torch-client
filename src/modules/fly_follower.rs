use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use azalea::entity::{LookDirection, Physics};
use azalea::player::GameProfileComponent;
use azalea::{Client, Vec3};
use azalea_registry::builtin::EntityKind;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;
use uuid::Uuid;

use super::chat_math::{GREEN, RED, say};
use super::registry::{Id, fly_follower as setting, options};
use super::sent::{Look, view_vector};
use super::{Edge, Phase, flight, nearby, pathfinder, store};
use crate::gui::keybinds::Bound;
use crate::lang::{tr, trf};
use crate::session::{SharedMutex, SideMutex};
use crate::util::lead::Track;

const GAIN: f64 = 0.15;
const EASE: f64 = 0.5;
const CLIMB_TICKS: u32 = 10;
const TELEPORT: f64 = 10.0;
const CAUGHT: f64 = 2.0;
const AIM: f64 = 0.0875;

options! {
    pub enum FollowPosition {
        Nearest = "Nearest",
        Behind = "Behind",
        Above = "Above",
        Orbit = "Orbit",
    }
}

static EDGE: Edge = Edge::new(Id::FlyFollower);

static PENDING: SideMutex<Option<Option<String>>> = SideMutex::new(None);
static ASKED: AtomicBool = AtomicBool::new(false);
static TAPPED: AtomicBool = AtomicBool::new(false);

static RUN: SideMutex<Run> = SideMutex::new(Run::NEW);

static MOTION: SideMutex<Option<Vec3>> = SideMutex::new(None);

struct Target {
    uuid: Uuid,
    name: String,
    fresh: bool,
    track: Option<Track>,
    at: Vec3,
    speed: Vec3,
    yaw: f32,
    lost: u32,
}

struct Run {
    target: Option<Target>,
    last: Option<String>,
    motion: Vec3,
    climb: u32,
    boost: bool,
    angle: f64,
}

impl Run {
    const NEW: Run = Run {
        target: None,
        last: None,
        motion: Vec3::ZERO,
        climb: 0,
        boost: false,
        angle: 0.0,
    };
}

pub fn request(name: Option<String>) {
    *PENDING.lock().unwrap() = Some(name);
    ASKED.store(true, Relaxed);
}

pub fn poll_key(keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>) {
    if !store().enabled(Id::FlyFollower) {
        return;
    }
    let pressed = match store().key(setting::KEY) {
        Bound::Unbound => false,
        Bound::Key(code) => keys.just_pressed(code),
        Bound::Mouse(button) => buttons.just_pressed(button),
    };
    if pressed {
        TAPPED.store(true, Relaxed);
    }
}

fn keyed() -> bool {
    !matches!(store().key(setting::KEY), Bound::Unbound)
}

pub fn motion() -> Option<Vec3> {
    if !store().enabled(Id::FlyFollower) {
        return None;
    }
    *MOTION.lock().unwrap()
}

pub fn reset() {
    ASKED.store(false, Relaxed);
    TAPPED.store(false, Relaxed);
    *PENDING.lock().unwrap() = None;
    *MOTION.lock().unwrap() = None;
    RUN.lock().unwrap().target = None;
    if store().armed(Id::FlyFollower) && !keyed() {
        store().set_enabled(Id::FlyFollower, false);
    }
}

pub fn tick(bot: &Client, shared: &SharedMutex) {
    let phase = EDGE.poll(store());
    let asked = ASKED.swap(false, Relaxed);
    let tapped = TAPPED.swap(false, Relaxed);
    if phase == Phase::Off && !asked {
        return;
    }
    let request = if asked {
        PENDING.lock().unwrap().take()
    } else {
        None
    };
    let mut run = std::mem::replace(&mut *RUN.lock().unwrap(), Run::NEW);
    let motion = follow(bot, shared, &mut run, phase, request, tapped);
    run.motion = motion.unwrap_or(Vec3::ZERO);
    *MOTION.lock().unwrap() = motion;
    *RUN.lock().unwrap() = run;
}

fn follow(
    bot: &Client,
    shared: &SharedMutex,
    run: &mut Run,
    phase: Phase,
    request: Option<Option<String>>,
    tapped: bool,
) -> Option<Vec3> {
    let s = store();
    if phase == Phase::Stopped {
        stopped(shared, run);
    }
    match request {
        Some(Some(name)) => begin(bot, shared, run, &name),
        Some(None) if run.target.is_none() => {
            say(shared, RED, tr!("pathfinder.follow_who"));
        }
        Some(None) => {
            stopped(shared, run);
            return None;
        }
        None if tapped => tap(bot, shared, run),
        None if phase == Phase::Started && run.target.is_none() && !keyed() => {
            match run.last.clone() {
                Some(name) => begin(bot, shared, run, &name),
                None => {
                    say(shared, RED, tr!("pathfinder.follow_who"));
                }
            }
        }
        None => {}
    }

    let Some(target) = &mut run.target else {
        if !keyed() {
            s.set_enabled(Id::FlyFollower, false);
        }
        return None;
    };
    if !s.enabled(Id::Flight) {
        let text = trf!("modmsg.fly_follower.flight_off", target.name);
        end(shared, run, RED, text);
        return None;
    }
    let (gone, hand) = {
        let st = shared.lock().unwrap();
        (
            !st.in_world || st.session.dead,
            st.hand_move_keys & pathfinder::TAKEOVER != 0,
        )
    };
    let fresh = std::mem::take(&mut target.fresh);
    if gone || (!fresh && pathfinder::user_route()) {
        stopped(shared, run);
        return None;
    }
    let feet = bot.position().ok()?;
    let seen = bot.entity_by_uuid(target.uuid).and_then(|e| {
        let at = e.position().ok()?;
        let yaw = e
            .component::<LookDirection>()
            .map_or(target.yaw, |look| look.y_rot());
        Some((at, yaw))
    });
    match seen {
        Some((at, yaw)) => {
            if target.lost > 0 {
                target.lost = 0;
                target.track = None;
                say(
                    shared,
                    GREEN,
                    trf!("modmsg.fly_follower.found", target.name),
                );
            }
            let to = [at.x, at.y, at.z];
            let track = target
                .track
                .map_or_else(|| Track::new(0, to), |t| t.then_within(to, TELEPORT));
            let [x, y, z] = track.speed();
            target.track = Some(track);
            target.at = at;
            target.speed = Vec3::new(x, y, z);
            target.yaw = yaw;
        }
        None => {
            if target.lost >= (s.num(setting::CHASE_LOST) * 20.0) as u32 {
                let text = trf!("pathfinder.lost", target.name);
                end(shared, run, RED, text);
                return None;
            }
            if target.lost == 0 {
                target.speed.y = 0.0;
                say(
                    shared,
                    RED,
                    trf!("modmsg.fly_follower.lost_sight", target.name),
                );
            }
            target.lost += 1;
            target.at = target.at + target.speed;
        }
    }

    let (velocity, blocked) = {
        let physics = bot.component::<Physics>().ok()?;
        (physics.velocity, physics.horizontal_collision)
    };
    if hand || crate::client::tracking::local_vehicle_id().is_some() {
        run.climb = 0;
        return None;
    }

    let distance = f64::from(s.num(setting::DISTANCE));
    let gap = target.at - feet;
    let away = gap.length();
    let near = distance + CAUGHT;
    let from = f64::from(s.num(setting::CATCH_UP_FROM)).max(near);
    run.boost = s.flag(setting::CATCH_UP) && (away > from || (run.boost && away > near));
    let mut cap = s.num(setting::SPEED_CAP);
    if run.boost {
        cap = cap.max(s.num(setting::CATCH_UP_CAP));
    }
    let (across, up) = flight::top_speed();
    let top = (across * f64::from(cap), up * f64::from(cap));

    let position = s.choice(setting::POSITION);
    let turn = if gap.horizontal_distance() > near {
        run.angle = (-gap.z).atan2(-gap.x);
        0.0
    } else {
        f64::from(s.num(setting::ORBIT_SPEED)).to_radians() / 20.0
    };
    let (want, reach) = match spot(position, distance, target.yaw, &mut run.angle, turn) {
        None => (trail(gap, target.speed, distance), distance),
        Some((offset, drift)) => (hold(gap + offset, target.speed + drift), distance + 1.0),
    };
    let was = if run.motion == Vec3::ZERO {
        velocity
    } else {
        run.motion
    };
    let mut motion = fly(want, top, was);
    if blocked && away > reach {
        run.climb = CLIMB_TICKS;
        motion.y = top.1;
    } else if run.climb > 0 {
        run.climb -= 1;
        motion.y = motion.y.max(0.0);
    }
    Some(motion)
}

fn tap(bot: &Client, shared: &SharedMutex, run: &mut Run) {
    let current = run.target.as_ref().map(|t| t.uuid);
    match crosshair(bot, shared) {
        Some((uuid, name)) if current != Some(uuid) => lock_on(bot, shared, run, uuid, name),
        _ if current.is_some() => stopped(shared, run),
        _ => {
            say(shared, RED, tr!("modmsg.fly_follower.no_aim"));
        }
    }
}

fn crosshair(bot: &Client, shared: &SharedMutex) -> Option<(Uuid, String)> {
    let dir = {
        let st = shared.lock().unwrap();
        view_vector(Look::from_camera(st.camera_yaw, st.camera_pitch))
    };
    let eye = bot.eye_position().ok()?;
    let mut best: Option<((f64, f64), Uuid, String)> = None;
    nearby::each(bot, |e| {
        if e.kind != EntityKind::Player {
            return;
        }
        let b = &e.physics.bounding_box;
        let Some(miss) = off_aim(eye, Vec3::new(dir[0], dir[1], dir[2]), b.min, b.max) else {
            return;
        };
        if miss.0 > AIM || best.as_ref().is_some_and(|(m, ..)| *m <= miss) {
            return;
        }
        if let Some(p) = e.world.get::<GameProfileComponent>(e.entity) {
            best = Some((miss, p.0.uuid, p.0.name.clone()));
        }
    });
    best.map(|(_, uuid, name)| (uuid, name))
}

fn off_aim(eye: Vec3, dir: Vec3, min: Vec3, max: Vec3) -> Option<(f64, f64)> {
    let along = ((min + max) * 0.5 - eye).dot(dir);
    if along <= 0.0 {
        return None;
    }
    let at = eye + dir * along;
    let nearest = at.max(min).min(max);
    Some(((at - nearest).length() / along, along))
}

fn begin(bot: &Client, shared: &SharedMutex, run: &mut Run, name: &str) {
    let (uuid, name) = match pathfinder::find_other(bot, name) {
        Ok(found) => found,
        Err(own) => {
            let text = if own {
                tr!("pathfinder.self").to_string()
            } else {
                trf!("pathfinder.unseen", name)
            };
            return say(shared, RED, text);
        }
    };
    lock_on(bot, shared, run, uuid, name);
}

fn lock_on(bot: &Client, shared: &SharedMutex, run: &mut Run, uuid: Uuid, name: String) {
    let s = store();
    if run.target.as_ref().is_some_and(|t| t.uuid == uuid) {
        return say(shared, GREEN, trf!("pathfinder.already_following", name));
    }
    s.set_enabled(Id::FlyFollower, true);
    if !s.enabled(Id::FlyFollower) {
        return say(shared, RED, tr!("modmsg.fly_follower.profile"));
    }
    s.set_enabled(Id::Flight, true);
    if pathfinder::user_route() {
        pathfinder::request(pathfinder::Request::Stop);
    }
    say(shared, GREEN, trf!("pathfinder.following", name));
    run.last = Some(name.clone());
    run.target = Some(Target {
        uuid,
        name,
        fresh: true,
        track: None,
        at: bot.position().unwrap_or(Vec3::ZERO),
        speed: Vec3::ZERO,
        yaw: 0.0,
        lost: 0,
    });
    run.climb = 0;
    run.boost = false;
}

fn stopped(shared: &SharedMutex, run: &mut Run) {
    if let Some(target) = &run.target {
        let text = trf!("pathfinder.stopped_following", target.name);
        end(shared, run, GREEN, text);
    }
}

fn end(shared: &SharedMutex, run: &mut Run, rgb: u32, text: String) {
    run.target = None;
    if !keyed() {
        store().set_enabled(Id::FlyFollower, false);
    }
    say(shared, rgb, text);
}

fn spot(
    position: FollowPosition,
    distance: f64,
    yaw: f32,
    angle: &mut f64,
    turn: f64,
) -> Option<(Vec3, Vec3)> {
    match position {
        FollowPosition::Nearest => None,
        FollowPosition::Behind => {
            let [x, _, z] = view_vector(Look { yaw, pitch: 0.0 });
            Some((Vec3::new(-x, 0.0, -z) * distance, Vec3::ZERO))
        }
        FollowPosition::Above => Some((Vec3::new(0.0, distance, 0.0), Vec3::ZERO)),
        FollowPosition::Orbit => {
            let on_circle = |a: f64| Vec3::new(a.cos(), 0.0, a.sin()) * distance;
            let was = on_circle(*angle);
            *angle = (*angle + turn) % std::f64::consts::TAU;
            let now = on_circle(*angle);
            Some((now, now - was))
        }
    }
}

fn trail(gap: Vec3, speed: Vec3, distance: f64) -> Vec3 {
    let dist = gap.length();
    if dist < 1.0e-3 {
        return Vec3::ZERO;
    }
    let toward = gap * (1.0 / dist);
    toward * (speed.dot(toward) + GAIN * (dist - distance)).max(0.0)
}

fn hold(gap: Vec3, speed: Vec3) -> Vec3 {
    speed + gap * GAIN
}

fn fly(mut want: Vec3, top: (f64, f64), was: Vec3) -> Vec3 {
    let across = want.horizontal_distance();
    if across > top.0 {
        want.x *= top.0 / across;
        want.z *= top.0 / across;
    }
    want.y = want.y.clamp(-top.1, top.1);
    was + (want - was) * EASE
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: (f64, f64) = (1.2, 0.4);

    fn chase(start: Vec3, speed: Vec3, ticks: i32) -> (Vec3, Vec3) {
        let (mut me, mut motion) = (Vec3::ZERO, Vec3::ZERO);
        let mut track: Option<Track> = None;
        let mut gap = start;
        for tick in 0..ticks {
            let at = start + speed * f64::from(tick / 2 * 2);
            let to = [at.x, at.y, at.z];
            let t = track.map_or_else(|| Track::new(0, to), |t| t.then_within(to, TELEPORT));
            track = Some(t);
            let [x, y, z] = t.speed();
            gap = at - me;
            motion = fly(trail(gap, Vec3::new(x, y, z), 3.0), TOP, motion);
            assert!(motion.horizontal_distance() <= TOP.0 + 1e-9 && motion.y.abs() <= TOP.1 + 1e-9);
            me = me + motion;
        }
        (gap, motion)
    }

    #[test]
    fn it_stops_at_the_distance_from_a_standing_target() {
        let (gap, motion) = chase(Vec3::new(20.0, 5.0, -10.0), Vec3::ZERO, 300);
        assert!((gap.length() - 3.0).abs() < 0.3, "{gap:?}");
        assert!(motion.length() < 0.01, "{motion:?}");
    }

    #[test]
    fn it_settles_at_the_speed_of_a_target_under_the_cap() {
        let (gap, motion) = chase(Vec3::new(20.0, 0.0, 0.0), Vec3::new(1.1, 0.0, 0.0), 600);
        assert!((gap.length() - 3.0).abs() < 1.2, "{gap:?}");
        assert!((motion.x - 1.1).abs() < 0.1, "{motion:?}");
    }

    #[test]
    fn a_target_over_the_cap_gets_away() {
        let (gap, motion) = chase(Vec3::new(20.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0), 200);
        assert!(gap.length() > 100.0, "{gap:?}");
        assert!((motion.x - TOP.0).abs() < 1e-6, "{motion:?}");
    }

    #[test]
    fn it_does_not_back_away() {
        let toward_me = trail(Vec3::new(2.0, 0.0, 0.0), Vec3::new(-0.5, 0.0, 0.0), 3.0);
        assert_eq!(toward_me, Vec3::ZERO);
    }

    #[test]
    fn behind_is_opposite_the_look() {
        let (offset, drift) = spot(FollowPosition::Behind, 3.0, 0.0, &mut 0.0, 0.1).unwrap();
        assert!(
            (offset - Vec3::new(0.0, 0.0, -3.0)).length() < 1e-6,
            "{offset:?}"
        );
        assert_eq!(drift, Vec3::ZERO);
    }

    #[test]
    fn an_orbit_keeps_its_distance() {
        let (mut me, mut motion, mut angle) = (Vec3::new(3.0, 0.0, 0.0), Vec3::ZERO, 0.0);
        for tick in 0..400 {
            let (offset, drift) = spot(FollowPosition::Orbit, 3.0, 0.0, &mut angle, 0.08).unwrap();
            motion = fly(hold(offset - me, drift), TOP, motion);
            me = me + motion;
            assert!(
                tick < 100 || (me.length() - 3.0).abs() < 0.3,
                "tick {tick}: {me:?}"
            );
        }
    }

    #[test]
    fn the_aim_prefers_the_player_nearer_the_crosshair() {
        let ahead = Vec3::new(0.0, 0.0, 1.0);
        let on = off_aim(
            Vec3::ZERO,
            ahead,
            Vec3::new(-0.3, -1.0, 40.0),
            Vec3::new(0.3, 0.8, 40.6),
        )
        .unwrap();
        let aside = off_aim(
            Vec3::ZERO,
            ahead,
            Vec3::new(1.0, -1.0, 10.0),
            Vec3::new(1.6, 0.8, 10.6),
        )
        .unwrap();
        assert_eq!(on.0, 0.0);
        assert!(aside > on && aside.0 > AIM, "{aside:?}");
        assert!(
            off_aim(
                Vec3::ZERO,
                ahead,
                Vec3::new(-0.3, 0.0, -5.0),
                Vec3::new(0.3, 1.8, -4.4)
            )
            .is_none()
        );
    }
}
