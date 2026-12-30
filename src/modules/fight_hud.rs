use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use azalea::Client;
use azalea::entity::Physics;

use super::auto_web::corners;
use super::edge::{Edge, Phase};
use super::hud_panels::TextPanel;
use super::reader::{self, Player, Use};
use super::registry::{Id, fight_hud as setting, handle::Toggle};
use super::{Store, store, threats};
use crate::gui::Snapshot;
use crate::gui::painter::Painter;
use crate::session::SharedMutex;

pub const WIDTH: f32 = 112.0;
pub const HEIGHT: f32 = TextPanel::height(5, 1) + TextPanel::ICONS_H;
const ICONS: usize = 6;

const GLIDE: f64 = 48.0;
const CLOSING: f64 = 0.2;
const LOWERED: i64 = 20;
const APART: i64 = 10;
const COMBO: i32 = 2;
const STALE_MS: u64 = 500;

const WHITE: u32 = 0xFF_FFFF;
const GREY: u32 = 0xAA_AAAA;
const GOOD: u32 = 0x55_FF55;
const WARN: u32 = 0xFF_AA00;
const BAD: u32 = 0xFF_5555;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Cue {
    Dive,
    Glide,
    Spent,
    Lowered,
    Eating,
    Drinking,
}

const ORDER: [(Cue, Toggle); 6] = [
    (Cue::Dive, setting::DIVE),
    (Cue::Glide, setting::GLIDE),
    (Cue::Spent, setting::SWING),
    (Cue::Lowered, setting::SHIELD),
    (Cue::Eating, setting::EATING),
    (Cue::Drinking, setting::EATING),
];

impl Cue {
    fn line(self) -> (&'static str, u32) {
        match self {
            Cue::Dive => (crate::lang::tr!("modmsg.fight_hud.dive"), BAD),
            Cue::Glide => (crate::lang::tr!("modmsg.fight_hud.glide"), WARN),
            Cue::Spent => (crate::lang::tr!("modmsg.fight_hud.spent"), GOOD),
            Cue::Lowered => (crate::lang::tr!("modmsg.fight_hud.lowered"), GOOD),
            Cue::Eating => (crate::lang::tr!("modmsg.fight_hud.eating"), GOOD),
            Cue::Drinking => (crate::lang::tr!("modmsg.fight_hud.drinking"), GOOD),
        }
    }

    #[cfg(feature = "audio")]
    fn play(self) {
        let (event, volume, pitch) = match self {
            Cue::Dive => ("entity.arrow.hit_player", 1.0, 0.7),
            Cue::Glide => ("entity.arrow.hit_player", 0.6, 1.2),
            Cue::Spent => ("ui.button.click", 0.25, 1.6),
            Cue::Lowered | Cue::Eating | Cue::Drinking => {
                ("entity.experience_orb.pickup", 0.3, 1.3)
            }
        };
        crate::audio::play(event, crate::audio::SoundCategory::Ui, volume, pitch);
    }
    #[cfg(not(feature = "audio"))]
    fn play(self) {}
}

struct Shown {
    at_ms: u64,
    name: Arc<str>,
    charge: f32,
    ready: bool,
    landed: u32,
    taken: u32,
    combo: i32,
    pops: u32,
    items: Vec<&'static str>,
    cue: Option<Cue>,
}

struct Sound {
    last: Option<Cue>,
    heard: Option<Cue>,
    at: i64,
}

impl Sound {
    const IDLE: Sound = Sound {
        last: None,
        heard: None,
        at: i64::MIN / 2,
    };

    fn due(&mut self, cue: Option<Cue>, now: i64) -> bool {
        if cue.is_none() || cue == self.last {
            self.last = cue;
            return false;
        }
        let urgent = cue == Some(Cue::Dive) && self.heard != cue;
        if !urgent && now - self.at < APART {
            return false;
        }
        self.last = cue;
        self.heard = cue;
        self.at = now;
        true
    }
}

static EDGE: Edge = Edge::new(Id::FightHud);
static SOUND: Mutex<Sound> = Mutex::new(Sound::IDLE);
static SHOWN: Mutex<Option<Arc<Shown>>> = Mutex::new(None);

fn shown() -> MutexGuard<'static, Option<Arc<Shown>>> {
    SHOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn enabled() -> bool {
    store().enabled(Id::FightHud)
}

pub(crate) fn tick(bot: &Client, shared: &SharedMutex) {
    let s = store();
    match EDGE.poll(s) {
        Phase::Off => return,
        Phase::Stopped => {
            *shown() = None;
            return;
        }
        Phase::Started => *SOUND.lock().unwrap() = Sound::IDLE,
        Phase::Running => {}
    }
    let now = crate::client::tracking::client_ticks();
    let found = subject(bot, shared, s, now);
    let lands = now + reader::lands_in(bot) as i64;
    let cue = found
        .as_ref()
        .and_then(|(p, on_the_way)| pick(s, |cue| signs(p, *on_the_way, cue, now, lands)));
    if SOUND.lock().unwrap().due(cue, now)
        && s.flag(setting::SOUND)
        && let Some(cue) = cue
    {
        cue.play();
    }
    let next = found.map(|(p, _)| {
        let fight = p.known.fight;
        let over = fight.over(now);
        let from = p.known.items.len().saturating_sub(ICONS);
        Arc::new(Shown {
            at_ms: crate::platform::time::epoch_ms(),
            charge: p.charge.at(now),
            ready: p.charge.ready(now),
            landed: if over { 0 } else { fight.landed },
            taken: if over { 0 } else { fight.taken },
            combo: if over { 0 } else { fight.combo },
            pops: p.known.pops,
            items: p.known.items[from..].to_vec(),
            name: p.name,
            cue,
        })
    });
    *shown() = next;
}

fn subject(
    bot: &Client,
    shared: &SharedMutex,
    s: &Store,
    now: i64,
) -> Option<(Player, Option<Cue>)> {
    if s.flag(setting::DIVE)
        && let Some(id) = diver(bot, shared)
        && let Some(p) = reader::foes().into_iter().find(|p| p.id == id)
    {
        return Some((p, Some(Cue::Dive)));
    }
    if s.flag(setting::GLIDE)
        && let Some(me) = bot
            .component::<Physics>()
            .ok()
            .map(|p| corners(&p.bounding_box))
        && let Some(p) = reader::foes()
            .into_iter()
            .find(|p| glides_in(p, super::sent::centre(me.0, me.1)))
    {
        return Some((p, Some(Cue::Glide)));
    }
    reader::opponent(now).map(|p| (p, None))
}

fn diver(bot: &Client, shared: &SharedMutex) -> Option<i32> {
    let dives = threats::dives(bot, shared)?;
    let body = corners(&bot.component::<Physics>().ok()?.bounding_box);
    let first = dives
        .strikes(std::slice::from_ref(&body), usize::MAX)
        .min_by_key(|s| s.first)?;
    Some(first.id)
}

fn glides_in(p: &Player, me: [f64; 3]) -> bool {
    if !p.motion.gliding || p.known.mace.is_none() || p.far > GLIDE {
        return false;
    }
    let at = super::sent::centre(p.body.0, p.body.1);
    let to = [me[0] - at[0], me[1] - at[1], me[2] - at[2]];
    let v = p.motion.speed;
    let along = to[0] * v[0] + to[1] * v[1] + to[2] * v[2];
    along > CLOSING * super::sent::distance(at, me)
}

fn pick(s: &Store, seen: impl Fn(Cue) -> bool) -> Option<Cue> {
    first(|toggle| s.flag(toggle), seen)
}

fn first(on: impl Fn(Toggle) -> bool, seen: impl Fn(Cue) -> bool) -> Option<Cue> {
    ORDER
        .into_iter()
        .find(|&(cue, toggle)| on(toggle) && seen(cue))
        .map(|(cue, _)| cue)
}

fn signs(p: &Player, mace: Option<Cue>, cue: Cue, now: i64, lands: i64) -> bool {
    match cue {
        Cue::Dive | Cue::Glide => mace == Some(cue),
        Cue::Spent => super::triggerbot::is_weapon(p.main) && !p.charge.ready(lands),
        Cue::Lowered => now - p.lowered < LOWERED && !matches!(p.using, Some((Use::Shield, _))),
        Cue::Eating => matches!(p.using, Some((Use::Eat, _))),
        Cue::Drinking => matches!(p.using, Some((Use::Drink, _))),
    }
}

pub fn draw(p: &mut Painter, _: &Snapshot) {
    let Some(shown) = shown().clone() else {
        return;
    };
    if crate::platform::time::epoch_ms().saturating_sub(shown.at_ms) > STALE_MS {
        return;
    }
    let mut panel = TextPanel::new(p, WIDTH);
    panel.text(&shown.name, WHITE);
    panel.bar(shown.charge, if shown.ready { BAD } else { GOOD });
    panel.text(
        &crate::lang::trf!("modmsg.fight_hud.hits", shown.landed, shown.taken),
        GREY,
    );
    if shown.pops > 0 {
        panel.text(
            &crate::lang::trf!("modmsg.fight_hud.pops", shown.pops),
            GREY,
        );
    }
    if !shown.items.is_empty() {
        panel.icons(&shown.items);
    }
    if shown.combo >= COMBO {
        panel.text(
            &crate::lang::trf!("modmsg.fight_hud.combo", shown.combo),
            GOOD,
        );
    } else if shown.combo <= -COMBO {
        panel.text(
            &crate::lang::trf!("modmsg.fight_hud.combo_taken", -shown.combo),
            BAD,
        );
    }
    if let Some(cue) = shown.cue {
        let (line, rgb) = cue.line();
        panel.text(line, rgb);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_most_urgent_cue_that_is_on_shows() {
        let seen = |cue| matches!(cue, Cue::Dive | Cue::Spent | Cue::Eating);
        assert_eq!(first(|_| true, seen), Some(Cue::Dive));
        assert_eq!(first(|t| t.0 != setting::DIVE.0, seen), Some(Cue::Spent));
        assert_eq!(first(|t| t.0 == setting::EATING.0, seen), Some(Cue::Eating));
        assert_eq!(first(|_| false, seen), None);
        assert_eq!(first(|_| true, |_| false), None);
    }

    #[test]
    fn a_cue_sounds_once() {
        let mut s = Sound::IDLE;
        assert!(s.due(Some(Cue::Spent), 100));
        assert!(!s.due(Some(Cue::Spent), 101));
        assert!(!s.due(None, 102));
        assert!(!s.due(Some(Cue::Spent), 103));
        assert!(s.due(Some(Cue::Dive), 104));
        assert!(!s.due(None, 105));
        assert!(!s.due(Some(Cue::Dive), 106));
        assert!(s.due(Some(Cue::Dive), 114));
        assert!(!s.due(Some(Cue::Dive), 130));
        assert!(!s.due(None, 131));
        assert!(s.due(Some(Cue::Eating), 132));
        assert!(!s.due(Some(Cue::Glide), 137));
        assert!(!s.due(Some(Cue::Glide), 141));
        assert!(s.due(Some(Cue::Glide), 142));
        assert!(!s.due(Some(Cue::Glide), 143));
    }
}
