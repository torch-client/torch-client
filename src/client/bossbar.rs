use std::sync::{Arc, Mutex};

use azalea_protocol::packets::game::ClientboundGamePacket;
use azalea_protocol::packets::game::c_boss_event::{
    BossBarColor, BossBarOverlay, Operation, Style as BossStyle,
};

use crate::client::chat_text::to_spans;
use crate::platform::time::Instant;
use crate::session::SharedMutex;
use crate::text::Span;
use crate::util::global;

#[derive(Clone)]
pub struct BossBar {
    pub name: Vec<Span>,
    pub from: f32,
    pub target: f32,
    pub set_at: Instant,
    pub color: u8,
    pub overlay: u8,
    pub darken: bool,
    #[cfg_attr(not(feature = "audio"), allow(dead_code))]
    pub music: bool,
    pub fog: bool,
}

impl BossBar {
    pub fn progress(&self) -> f32 {
        let t = (self.set_at.elapsed().as_secs_f32() / 0.1).clamp(0.0, 1.0);
        (self.from + (self.target - self.from) * t).clamp(0.0, 1.0)
    }
}

struct Bar {
    id: u128,
    bar: BossBar,
}

global!(fn state() -> Mutex<Vec<Bar>>);

#[inline]
fn bar_mut(bars: &mut [Bar], id: u128) -> Option<&mut BossBar> {
    bars.iter_mut().find(|b| b.id == id).map(|b| &mut b.bar)
}

pub(crate) fn reset() {
    state().lock().unwrap().clear();
}

pub(crate) fn packet(shared: &SharedMutex, packet: &ClientboundGamePacket) {
    let ClientboundGamePacket::BossEvent(p) = packet else {
        return;
    };
    let id = p.id.as_u128();
    let mut bars = state().lock().unwrap();

    match &p.operation {
        Operation::Add(add) => {
            let bar = BossBar {
                name: to_spans(&add.name),
                from: add.progress.clamp(0.0, 1.0),
                target: add.progress.clamp(0.0, 1.0),
                set_at: Instant::now(),
                color: color_index(add.style.color),
                overlay: overlay_index(add.style.overlay),
                darken: add.properties.darken_screen,
                music: add.properties.play_music,
                fog: add.properties.create_world_fog,
            };
            match bar_mut(&mut bars, id) {
                Some(existing) => *existing = bar,
                None => bars.push(Bar { id, bar }),
            }
        }
        Operation::Remove => bars.retain(|b| b.id != id),
        Operation::UpdateProgress(progress) => {
            if let Some(bar) = bar_mut(&mut bars, id) {
                bar.from = bar.progress();
                bar.target = progress.clamp(0.0, 1.0);
                bar.set_at = Instant::now();
            }
        }
        Operation::UpdateName(name) => {
            if let Some(bar) = bar_mut(&mut bars, id) {
                bar.name = to_spans(name);
            }
        }
        Operation::UpdateStyle(BossStyle { color, overlay }) => {
            if let Some(bar) = bar_mut(&mut bars, id) {
                bar.color = color_index(*color);
                bar.overlay = overlay_index(*overlay);
            }
        }
        Operation::UpdateProperties(properties) => {
            if let Some(bar) = bar_mut(&mut bars, id) {
                bar.darken = properties.darken_screen;
                bar.music = properties.play_music;
                bar.fog = properties.create_world_fog;
            }
        }
    }

    let published = published(&bars);
    drop(bars);
    shared.lock().unwrap().session.boss_bars = Arc::new(published);
}

fn published(bars: &[Bar]) -> Vec<BossBar> {
    use crate::modules::name_protect::{Place, protect};

    bars.iter()
        .map(|b| {
            let mut bar = b.bar.clone();
            bar.name = protect(Place::Screen, bar.name);
            bar
        })
        .collect()
}

pub(crate) fn republish(shared: &SharedMutex) {
    let published = published(&state().lock().unwrap());
    shared.lock().unwrap().session.boss_bars = Arc::new(published);
}

fn color_index(color: BossBarColor) -> u8 {
    color as u8
}

fn overlay_index(overlay: BossBarOverlay) -> u8 {
    overlay as u8
}
