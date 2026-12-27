use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use parking_lot::Mutex;

use super::js;
use super::store::{Sounds, Source};
use crate::audio::SoundCategory;
use crate::audio::subset::Set;
use crate::audio::voice::{MAX_VOICES, PAN_RADIUS, Tag, held_gain, rate, reloaded, stops};
pub(in crate::audio) use crate::audio::voice::{Place, Play, StartLoop};

const PAN_STRENGTH: f32 = 0.41;

const SHOT_IDS: u64 = 1 << 52;

struct Held {
    entry_volume: f32,
    entry_pitch: f32,
    volume: f32,
    pitch: f32,
    attenuation: f32,
    pan: Option<[f32; 3]>,
    live: Option<Arc<AtomicUsize>>,
}

impl Held {
    fn gain(&self, category: SoundCategory) -> f32 {
        held_gain(self.volume, self.entry_volume, category, self.attenuation)
    }

    fn rate(&self) -> f32 {
        rate(self.pitch, self.entry_pitch)
    }

    fn push(&self, id: u64, category: SoundCategory) {
        js::mc_audio_set(id as f64, self.gain(category), self.rate(), pan(self.pan));
    }
}

struct Voice {
    tag: Tag,
    held: Option<Held>,
}

impl Voice {
    fn over(&self) {
        if let Some(live) = self.held.as_ref().and_then(|held| held.live.as_ref()) {
            live.store(0, Ordering::Relaxed);
        }
    }
}

struct State {
    sounds: Sounds,
    voices: HashMap<u64, Voice>,
    shots: usize,
    next_shot: u64,
}

impl State {
    fn forget(&mut self, id: u64) -> bool {
        let Some(voice) = self.voices.remove(&id) else {
            return false;
        };
        if voice.held.is_none() {
            self.shots -= 1;
        }
        voice.over();
        true
    }

    fn drop_voice(&mut self, id: u64) {
        if self.forget(id) {
            js::mc_audio_stop(id as f64);
        }
    }
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn pan(relative: Option<[f32; 3]>) -> f32 {
    relative.map_or(0.0, |[x, _, _]| {
        (x / PAN_RADIUS).clamp(-1.0, 1.0) * PAN_STRENGTH
    })
}

fn ensure(sounds: &Sounds, key: &str) -> bool {
    if js::mc_audio_known(key) {
        return true;
    }
    match sounds.read(key) {
        Some(Source::Bytes(bytes)) => js::mc_audio_load(key, &bytes),
        Some(Source::Stored(hash)) => js::mc_audio_load_stored(key, hash),
        None => {
            crate::log_warn_once!("audio", "no such sound in the set: {key}");
            false
        }
    }
}

struct Start {
    gain: f32,
    rate: f32,
    pan: Option<[f32; 3]>,
    looped: bool,
    stream: bool,
}

fn begin(sounds: &Sounds, id: u64, key: &str, start: Start) -> Option<bool> {
    let Start {
        gain,
        rate,
        pan: to,
        looped,
        stream,
    } = start;
    let (id, placed) = (id as f64, to.is_some());
    if stream
        && !looped
        && let Some(Source::Stored(hash)) = sounds.read(key)
    {
        return Some(js::mc_audio_stream(
            id,
            key,
            hash,
            gain,
            rate,
            pan(to),
            placed,
        ));
    }
    ensure(sounds, key).then(|| js::mc_audio_start(id, key, gain, rate, pan(to), placed, looped))
}

pub(in crate::audio) fn running() -> Option<Set> {
    STATE.lock().as_ref().map(|state| state.sounds.set())
}

pub(in crate::audio) fn open(sounds: Sounds) {
    let defs = match build_defs(&sounds) {
        Ok(defs) => defs,
        Err(e) => {
            crate::log_warn!("audio", "{e}");
            return;
        }
    };
    crate::log_info!(
        "audio",
        "web audio ready: {:?} set, {} events over {} files",
        sounds.set(),
        defs.len(),
        sounds.len()
    );
    let mut state = STATE.lock();
    match state.as_mut() {
        Some(state) => {
            js::mc_audio_forget();
            state.sounds = sounds;
        }
        None => {
            *state = Some(State {
                sounds,
                voices: HashMap::new(),
                shots: 0,
                next_shot: SHOT_IDS,
            })
        }
    }
    drop(state);
    crate::audio::install_defs(defs);
}

fn build_defs(sounds: &Sounds) -> Result<crate::audio::defs::Defs, String> {
    #[cfg(resource_packs)]
    let has = |key: &str| sounds.has(key);
    #[cfg(not(resource_packs))]
    let has = |_: &str| true;
    crate::audio::stack_defs(&sounds.defs, &has)
}

pub(in crate::audio) fn service() {
    let ended = js::mc_audio_ended();
    if ended.length() == 0 {
        return;
    }
    let mut state = STATE.lock();
    let Some(state) = state.as_mut() else {
        return;
    };
    for id in ended.iter().filter_map(|id| id.as_f64()) {
        state.forget(id as u64);
    }
}

pub(in crate::audio) fn play(sound: Play) {
    service();
    let mut state = STATE.lock();
    let Some(state) = state.as_mut() else {
        return;
    };
    if state.shots >= MAX_VOICES {
        return;
    }
    let id = state.next_shot;
    let start = Start {
        gain: sound.volume,
        rate: sound.pitch.max(0.01),
        pan: sound.relative,
        looped: false,
        stream: sound.stream,
    };
    if begin(&state.sounds, id, &sound.key, start) == Some(true) {
        state.next_shot += 1;
        state.shots += 1;
        state.voices.insert(
            id,
            Voice {
                tag: (sound.event, sound.category),
                held: None,
            },
        );
    }
}

pub(in crate::audio) fn stop(category: Option<SoundCategory>, event: Option<&'static str>) {
    let mut state = STATE.lock();
    let Some(state) = state.as_mut() else {
        return;
    };
    let stopped: Vec<u64> = state
        .voices
        .iter()
        .filter(|(_, voice)| stops(&voice.tag, category, event))
        .map(|(id, _)| *id)
        .collect();
    for id in stopped {
        state.drop_voice(id);
    }
}

pub(in crate::audio) fn start_loop(start: StartLoop) -> bool {
    service();
    let mut state = STATE.lock();
    let Some(state) = state.as_mut() else {
        return false;
    };
    let (pan_to, attenuation) = Place::split(start.place);
    let held = Held {
        entry_volume: start.entry_volume,
        entry_pitch: start.entry_pitch,
        volume: start.volume,
        pitch: start.pitch,
        attenuation,
        pan: pan_to,
        live: start.live,
    };
    let voice = Voice {
        tag: (start.event, start.category),
        held: Some(held),
    };
    let Some(held) = &voice.held else {
        return false;
    };
    let how = Start {
        gain: held.gain(start.category),
        rate: held.rate(),
        pan: held.pan,
        looped: held.live.is_none(),
        stream: start.stream,
    };
    let Some(started) = begin(&state.sounds, start.id, &start.key, how) else {
        voice.over();
        return true;
    };
    if started {
        state.voices.insert(start.id, voice);
    }
    started
}

pub(in crate::audio) fn update_loop(id: u64, volume: f32, pitch: f32, place: Option<Place>) {
    let mut state = STATE.lock();
    let Some(voice) = state.as_mut().and_then(|state| state.voices.get_mut(&id)) else {
        return;
    };
    let category = voice.tag.1;
    let Some(held) = voice.held.as_mut() else {
        return;
    };
    held.volume = volume;
    held.pitch = pitch;
    if let Some(place) = place {
        held.attenuation = place.attenuation;
        if held.pan.is_some() {
            held.pan = Some(place.pan);
        }
    }
    held.push(id, category);
}

pub(in crate::audio) fn refold() {
    let state = STATE.lock();
    let Some(state) = state.as_ref() else {
        return;
    };
    for (id, voice) in &state.voices {
        if let Some(held) = &voice.held {
            held.push(*id, voice.tag.1);
        }
    }
}

pub(in crate::audio) fn end_loop(id: u64) {
    let mut state = STATE.lock();
    let Some(state) = state.as_mut() else {
        return;
    };
    state.drop_voice(id);
}

pub(in crate::audio) fn installed_defs() -> Option<String> {
    STATE.lock().as_ref().map(|state| state.sounds.defs.clone())
}

pub(in crate::audio) fn replace_defs(text: String) {
    if let Some(state) = STATE.lock().as_mut() {
        state.sounds.defs = text;
    }
    reload();
}

pub(in crate::audio) fn reload() {
    let state = STATE.lock();
    let Some(state) = state.as_ref() else {
        return;
    };
    js::mc_audio_forget();
    reloaded(build_defs(&state.sounds));
}
