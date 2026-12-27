use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use super::SoundCategory;

pub(super) struct Play {
    pub key: Arc<str>,
    pub event: &'static str,
    pub category: SoundCategory,
    pub volume: f32,
    pub pitch: f32,
    pub relative: Option<[f32; 3]>,
    pub stream: bool,
}

pub(super) struct StartLoop {
    pub id: u64,
    pub key: Arc<str>,
    pub event: &'static str,
    pub category: SoundCategory,
    pub entry_volume: f32,
    pub entry_pitch: f32,
    pub volume: f32,
    pub pitch: f32,
    pub stream: bool,
    pub place: Option<Place>,
    pub live: Option<Arc<AtomicUsize>>,
}

#[derive(Clone, Copy)]
pub(super) struct Place {
    pub attenuation: f32,
    pub pan: [f32; 3],
}

impl Place {
    pub(super) fn split(place: Option<Place>) -> (Option<[f32; 3]>, f32) {
        match place {
            None => (None, 1.0),
            Some(place) => (Some(place.pan), place.attenuation),
        }
    }
}

pub(super) type Tag = (&'static str, SoundCategory);

pub(super) fn stops(
    tag: &Tag,
    category: Option<SoundCategory>,
    event: Option<&'static str>,
) -> bool {
    category.is_none_or(|c| c == tag.1) && event.is_none_or(|e| e == tag.0)
}

pub(super) fn held_gain(
    volume: f32,
    entry_volume: f32,
    category: SoundCategory,
    attenuation: f32,
) -> f32 {
    (volume * entry_volume).clamp(0.0, 1.0) * super::bus_gain(category) * attenuation
}

pub(super) fn rate(pitch: f32, entry_pitch: f32) -> f32 {
    let pitch = pitch * entry_pitch;
    if pitch.is_finite() {
        pitch.clamp(0.5, 2.0)
    } else {
        1.0
    }
}

pub(super) fn reloaded(defs: Result<super::defs::Defs, String>) {
    match defs {
        Ok(defs) => {
            crate::log_info!("audio", "sounds reloaded: {} events", defs.len());
            super::install_defs(defs);
        }
        Err(e) => crate::log_warn!("audio", "{e}"),
    }
}

pub(super) const MAX_VOICES: usize = 32;

pub(super) const EAR_OFFSET: f32 = 0.125;

pub const PAN_RADIUS: f32 = 1.0 - EAR_OFFSET;
