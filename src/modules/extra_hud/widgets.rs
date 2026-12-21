use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, PoisonError};

use azalea::player::GameProfileComponent;
use azalea_inventory::ItemStack;
use azalea_registry::builtin::ItemKind;

use super::setting;
use crate::gui::Snapshot;
use crate::gui::painter::Painter;
use crate::modules::hud_panels::TextPanel;
use crate::modules::store;
use crate::session::SlotStack;

pub const PING_W: f32 = 76.0;
pub const CLOCK_W: f32 = 36.0;
pub const SPEED_W: f32 = 92.0;
pub const TEXT_H: f32 = TextPanel::height(1, 0);
pub const HELD_W: f32 = 48.0;
pub const HELD_H: f32 = 18.0;

const TEXT_RGB: u32 = 0xFF_FFFF;

#[derive(Clone, Default)]
pub struct Readout {
    pub ping: Option<i32>,
    pub speed: u32,
    pub held: Option<Arc<HeldCount>>,
}

pub struct HeldCount {
    pub stack: SlotStack,
    pub total: u32,
}

pub(crate) fn readout(
    bot: &azalea::Client,
    x: f64,
    z: f64,
    held: Option<Arc<HeldCount>>,
) -> Readout {
    if !super::enabled() {
        return Readout::default();
    }
    let s = store();
    let ping = if s.flag(setting::PING) {
        let own = bot
            .component::<GameProfileComponent>()
            .map(|p| p.0.uuid.as_u128())
            .unwrap_or(0);
        crate::client::tablist::with_lookup(|l| l.latency(own)).filter(|&ms| ms > 0)
    } else {
        None
    };
    let speed = if s.flag(setting::SPEED) {
        let now = crate::client::tracking::client_ticks();
        let teleported = TELEPORTED.swap(false, Relaxed);
        SPEED
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .tick(x, z, now, teleported)
    } else {
        0
    };
    Readout { ping, speed, held }
}

static SPEED: Mutex<SpeedTracker> = Mutex::new(SpeedTracker::new());
static TELEPORTED: AtomicBool = AtomicBool::new(false);

pub fn note_teleport() {
    if super::enabled() && store().flag(setting::SPEED) {
        TELEPORTED.store(true, Relaxed);
    }
}

struct SpeedTracker {
    from: [f64; 2],
    since: i64,
    last: i64,
    tenths: u32,
}

impl SpeedTracker {
    const SAMPLE: i64 = 5;
    const MAX: f64 = 200.0;

    const fn new() -> Self {
        SpeedTracker {
            from: [0.0; 2],
            since: 0,
            last: 0,
            tenths: 0,
        }
    }

    fn tick(&mut self, x: f64, z: f64, now: i64, teleported: bool) -> u32 {
        let fresh = teleported || self.last + 1 != now;
        self.last = now;
        if fresh {
            self.tenths = 0;
        } else if now - self.since < Self::SAMPLE {
            return self.tenths;
        } else {
            let blocks = (x - self.from[0]).hypot(z - self.from[1]);
            let speed = blocks * 20.0 / (now - self.since) as f64;
            self.tenths = if speed > Self::MAX {
                0
            } else {
                (speed * 10.0).round() as u32
            };
        }
        self.from = [x, z];
        self.since = now;
        self.tenths
    }
}

pub(crate) fn held(slots: &[ItemStack], selected: usize) -> Option<(usize, u32)> {
    (super::enabled() && store().flag(setting::HELD))
        .then(|| count(slots, selected))
        .flatten()
}

fn count(slots: &[ItemStack], selected: usize) -> Option<(usize, u32)> {
    let held = slots
        .get(36 + selected)?
        .as_present()
        .filter(|s| !s.is_empty())?;
    let ranged = matches!(held.known_kind(), Some(ItemKind::Bow | ItemKind::Crossbow));
    let (mut icon, mut total) = (None, 0u32);
    for i in std::iter::once(45).chain(36..45).chain(9..36) {
        let Some(s) = slots
            .get(i)
            .and_then(ItemStack::as_present)
            .filter(|s| !s.is_empty())
        else {
            continue;
        };
        let counts = if ranged {
            matches!(
                s.known_kind(),
                Some(ItemKind::Arrow | ItemKind::SpectralArrow | ItemKind::TippedArrow)
            )
        } else {
            s.is_same_item_and_components(held)
        };
        if counts {
            icon.get_or_insert(i);
            total += s.count as u32;
        }
    }
    if !ranged && total == 1 && azalea_inventory::bundle::max_stack_size(held) <= 1 {
        return None;
    }
    icon.map(|i| (i, total))
}

fn clock_text(local_secs: i64) -> String {
    let minutes = local_secs.rem_euclid(86_400) / 60;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

pub fn draw_clock(p: &mut Painter, _: &Snapshot) {
    use crate::platform::time::{local_secs, unix_time};
    let now = local_secs(unix_time().as_secs() as i64);
    TextPanel::new(p, CLOCK_W).text(&clock_text(now), TEXT_RGB);
}

pub fn draw_ping(p: &mut Painter, snap: &Snapshot) {
    let Some(ms) = snap.extra_hud.ping else {
        return;
    };
    TextPanel::new(p, PING_W).text(&crate::lang::trf!("modmsg.extra_hud.ping", ms), TEXT_RGB);
}

pub fn draw_speed(p: &mut Painter, snap: &Snapshot) {
    let tenths = snap.extra_hud.speed;
    let speed = format!("{}.{}", tenths / 10, tenths % 10);
    TextPanel::new(p, SPEED_W).text(
        &crate::lang::trf!("modmsg.extra_hud.speed", speed),
        TEXT_RGB,
    );
}

pub fn draw_held(p: &mut Painter, snap: &Snapshot) {
    if snap.gamemode == crate::session::Gamemode::Spectator {
        return;
    }
    let Some(held) = &snap.extra_hud.held else {
        return;
    };
    p.fill(0.0, 0.0, HELD_W, HELD_H, TextPanel::BACKGROUND);
    p.stack_icon(&held.stack, 2.0, 1.0);
    p.text_plain(&held.total.to_string(), 21.0, 5.0, TEXT_RGB, true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_is_24_hour_and_two_digits() {
        assert_eq!(clock_text(0), "00:00");
        assert_eq!(clock_text(9 * 3600 + 5 * 60 + 59), "09:05");
        assert_eq!(clock_text(86_400 * 3 + 23 * 3600 + 59 * 60), "23:59");
        assert_eq!(clock_text(-60), "23:59");
    }

    fn walk(s: &mut SpeedTracker, x: &mut f64, from: i64, n: i64, step: f64) -> u32 {
        let mut shown = 0;
        for t in from..from + n {
            *x += step;
            shown = s.tick(*x, 0.0, t, false);
        }
        shown
    }

    #[test]
    fn speed_is_sampled_every_five_ticks() {
        let (mut s, mut x) = (SpeedTracker::new(), 0.0);
        assert_eq!(s.tick(0.0, 0.0, 100, false), 0);
        assert_eq!(walk(&mut s, &mut x, 101, 4, 0.2), 0, "no full sample yet");
        assert_eq!(walk(&mut s, &mut x, 105, 1, 0.2), 40);
        assert_eq!(
            walk(&mut s, &mut x, 106, 4, 0.0),
            40,
            "kept until the next sample"
        );
        assert_eq!(walk(&mut s, &mut x, 110, 1, 0.0), 0);
    }

    #[test]
    fn a_teleport_reads_as_zero() {
        let (mut s, mut x) = (SpeedTracker::new(), 0.0);
        s.tick(0.0, 0.0, 100, false);
        assert_eq!(walk(&mut s, &mut x, 101, 5, 0.2), 40);
        x += 8.0;
        assert_eq!(s.tick(x, 0.0, 106, true), 0);
        assert_eq!(walk(&mut s, &mut x, 107, 4, 0.2), 0);
        assert_eq!(walk(&mut s, &mut x, 111, 1, 0.2), 40);
        x += 500.0;
        assert_eq!(walk(&mut s, &mut x, 112, 5, 0.2), 0);
        assert_eq!(walk(&mut s, &mut x, 117, 5, 0.2), 40);
    }

    #[test]
    fn a_gap_in_the_ticks_starts_over() {
        let (mut s, mut x) = (SpeedTracker::new(), 0.0);
        s.tick(0.0, 0.0, 100, false);
        assert_eq!(walk(&mut s, &mut x, 101, 5, 0.2), 40);
        assert_eq!(s.tick(30.0, 0.0, 200, false), 0);
        assert_eq!(s.tick(30.0, 0.0, 205, false), 0);
    }

    fn menu(filled: &[(usize, ItemStack)]) -> Vec<ItemStack> {
        let mut slots = vec![ItemStack::Empty; 46];
        for (i, s) in filled {
            slots[*i] = s.clone();
        }
        slots
    }

    #[test]
    fn the_held_item_is_counted_everywhere_but_the_grid_and_armor() {
        let stone = |n| ItemStack::new(ItemKind::Stone, n);
        let slots = menu(&[
            (1, stone(5)),
            (9, stone(64)),
            (36, stone(3)),
            (40, ItemStack::new(ItemKind::Dirt, 9)),
            (45, stone(2)),
        ]);
        assert_eq!(count(&slots, 0).map(|(_, n)| n), Some(69));
        assert_eq!(count(&slots, 1), None, "an empty hand");
        assert_eq!(count(&[], 0), None, "no menu yet");
    }

    #[test]
    fn a_single_item_shows_only_if_it_stacks() {
        let slots = menu(&[
            (36, ItemStack::new(ItemKind::DiamondPickaxe, 1)),
            (37, ItemStack::new(ItemKind::Stone, 1)),
            (38, ItemStack::new(ItemKind::TotemOfUndying, 1)),
            (45, ItemStack::new(ItemKind::TotemOfUndying, 1)),
        ]);
        assert_eq!(count(&slots, 0), None);
        assert_eq!(count(&slots, 1), Some((37, 1)));
        assert_eq!(count(&slots, 2), Some((45, 2)));
    }

    #[test]
    fn a_bow_counts_every_arrow_and_tipped_arrows_count_by_potion() {
        use azalea_inventory::components::PotionContents;
        let tipped = |color, n| {
            ItemStack::new(ItemKind::TippedArrow, n).with_component::<PotionContents>(
                PotionContents {
                    custom_color: Some(color),
                    ..PotionContents::new()
                },
            )
        };
        let slots = menu(&[
            (10, ItemStack::new(ItemKind::Arrow, 10)),
            (36, ItemStack::new(ItemKind::Bow, 1)),
            (37, tipped(1, 4)),
            (11, tipped(1, 8)),
            (12, tipped(2, 16)),
        ]);
        assert_eq!(
            count(&slots, 0),
            Some((37, 38)),
            "the hotbar's are shot first"
        );
        assert_eq!(count(&slots, 1), Some((37, 12)));
        assert_eq!(
            count(&menu(&[(36, ItemStack::new(ItemKind::Crossbow, 1))]), 0),
            None
        );
    }
}
