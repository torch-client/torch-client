use std::collections::{BTreeMap, HashMap, VecDeque};
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rusty_opus::OpusDecoder;

use super::proto::Origin;
use crate::audio::{self, SoundCategory};

const RATE: i32 = 48_000;

const FRAME: usize = 960;

const MAX_DECODED: usize = 5760;

const HOLD: usize = 2;

const MAX_CONCEALED: i64 = 5;

const RESTART: Duration = Duration::from_secs(1);

const PREBUFFER: usize = 5 * FRAME;
const _: () = assert!(PREBUFFER > (HOLD + 2) * FRAME);

const MAX_BUFFERED: usize = 15 * FRAME;

pub(super) const MAX_CHANNELS: usize = 64;

#[derive(Debug, PartialEq)]
enum Step {
    Decode(Vec<u8>),
    Conceal(i64),
    Reset,
    End,
}

#[derive(Default)]
struct Order {
    last: Option<i64>,
    ended: Option<i64>,
    accepted: Option<Instant>,
    held: BTreeMap<i64, Vec<u8>>,
}

impl Order {
    fn push(&mut self, sequence: i64, opus: &[u8], now: Instant) -> Vec<Step> {
        let mut steps = Vec::new();
        let recent = self
            .accepted
            .is_some_and(|at| now.duration_since(at) < RESTART);
        let overtaken = |end: i64| (0..=HOLD as i64).contains(&end.saturating_sub(sequence));
        if recent && self.ended.is_some_and(overtaken) {
            return steps;
        }
        if self.last.is_some_and(|last| sequence <= last) {
            if recent {
                return steps;
            }
            self.last = None;
            self.held.clear();
            steps.push(Step::Reset);
        }
        self.accepted = Some(now);
        self.ended = None;
        self.held.insert(sequence, opus.to_vec());
        let ending = opus.is_empty();
        while let Some((&next, _)) = self.held.first_key_value() {
            let missing = self
                .last
                .map_or(0, |last| next.saturating_sub(last).saturating_sub(1));
            if missing > 0 && !ending && self.held.len() <= HOLD {
                break;
            }
            let Some((sequence, opus)) = self.held.pop_first() else {
                break;
            };
            match missing {
                0 => {}
                1..=MAX_CONCEALED => steps.push(Step::Conceal(missing)),
                _ => steps.push(Step::Reset),
            }
            if opus.is_empty() {
                self.last = None;
                self.ended = Some(sequence);
                steps.push(Step::End);
            } else {
                self.last = Some(sequence);
                steps.push(Step::Decode(opus));
            }
        }
        steps
    }
}

pub(super) struct Talker {
    order: Order,
    decoder: OpusDecoder,
    pub(super) heard: Instant,
}

impl Talker {
    pub(super) fn new(now: Instant) -> Option<Talker> {
        Some(Talker {
            order: Order::default(),
            decoder: decoder()?,
            heard: now,
        })
    }

    pub(super) fn receive(
        &mut self,
        sequence: i64,
        opus: &[u8],
        now: Instant,
        pcm: &mut Vec<f32>,
    ) -> bool {
        self.heard = now;
        let mut ended = false;
        for step in self.order.push(sequence, opus, now) {
            match step {
                Step::Decode(opus) => self.decode(&opus, MAX_DECODED, pcm),
                Step::Conceal(packets) => (0..packets).for_each(|_| self.decode(&[], FRAME, pcm)),
                Step::Reset => self.reset(),
                Step::End => {
                    self.reset();
                    ended = true;
                }
            }
        }
        ended
    }

    fn decode(&mut self, opus: &[u8], most: usize, pcm: &mut Vec<f32>) {
        let start = pcm.len();
        pcm.resize(start + most, 0.0);
        let decoded = match self.decoder.decode(opus, most, &mut pcm[start..]) {
            Ok(samples) => samples.min(most),
            Err(e) => {
                crate::log_warn_once!("voice", "a voice packet will not decode: {e:?}");
                0
            }
        };
        pcm.truncate(start + decoded);
    }

    fn reset(&mut self) {
        if let Some(fresh) = decoder() {
            self.decoder = fresh;
        }
    }
}

fn decoder() -> Option<OpusDecoder> {
    match OpusDecoder::new(RATE, 1) {
        Ok(decoder) => Some(decoder),
        Err(e) => {
            crate::log_warn_once!("voice", "no Opus decoder: {e:?}");
            None
        }
    }
}

struct Voice {
    pcm: VecDeque<f32>,
    origin: Origin,
    at: Option<[f64; 3]>,
    range: f32,
    playing: bool,
    ended: bool,
    gains: [f32; 2],
}

impl Voice {
    fn target(&self, bus: f32) -> [f32; 2] {
        let at = match self.origin {
            Origin::Everywhere => return [bus; 2],
            Origin::At(at) => Some(at),
            Origin::Entity(_) => self.at,
        };
        at.map_or([0.0; 2], |at| {
            audio::ear_gains(at, self.range).map(|gain| gain * bus)
        })
    }
}

#[derive(Default)]
pub(super) struct Mix {
    voices: Mutex<HashMap<u128, Voice>>,
}

impl Mix {
    pub(super) fn push(&self, channel: u128, origin: Origin, range: f32, pcm: &[f32], ended: bool) {
        let mut voices = self.voices.lock();
        if voices.len() >= MAX_CHANNELS && !voices.contains_key(&channel) {
            return;
        }
        let voice = voices.entry(channel).or_insert_with(|| Voice {
            pcm: VecDeque::new(),
            origin,
            at: None,
            range,
            playing: false,
            ended: false,
            gains: [0.0; 2],
        });
        if voice.origin != origin {
            voice.origin = origin;
            voice.at = None;
        }
        voice.range = range;
        voice.ended |= ended;
        voice.pcm.extend(pcm);
        if voice.pcm.len() > MAX_BUFFERED {
            let extra = voice.pcm.len() - PREBUFFER;
            voice.pcm.drain(..extra);
        }
    }

    pub(super) fn finish(&self, channel: u128) {
        if let Some(voice) = self.voices.lock().get_mut(&channel)
            && !voice.pcm.is_empty()
        {
            voice.ended = true;
        }
    }

    pub(super) fn remove(&self, channel: u128) {
        self.voices.lock().remove(&channel);
    }

    pub(super) fn speakers(&self) -> Vec<u128> {
        let voices = self.voices.lock();
        let heard = voices.values().filter(|voice| !voice.pcm.is_empty());
        heard
            .filter_map(|voice| match voice.origin {
                Origin::Entity(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    pub(super) fn place(&self, speaker: u128, at: Option<[f64; 3]>) {
        for voice in self.voices.lock().values_mut() {
            if voice.origin == Origin::Entity(speaker) {
                voice.at = at;
            }
        }
    }
}

impl audio::Live for Mix {
    fn fill(&self, out: &mut [f32]) {
        out.fill(0.0);
        let bus = audio::bus_gain(SoundCategory::Voice);
        let frames = out.len() / 2;
        for voice in self.voices.lock().values_mut() {
            let target = voice.target(bus);
            if !voice.playing {
                if voice.pcm.is_empty() {
                    voice.ended = false;
                }
                if voice.pcm.len() < PREBUFFER && !voice.ended {
                    continue;
                }
                voice.playing = true;
                voice.gains = target;
            }
            let from = voice.gains;
            let count = frames.min(voice.pcm.len());
            for (i, (sample, pair)) in voice
                .pcm
                .drain(..count)
                .zip(out.chunks_exact_mut(2))
                .enumerate()
            {
                let done = i as f32 / frames as f32;
                for (ear, out) in pair.iter_mut().enumerate() {
                    *out += sample * (from[ear] + (target[ear] - from[ear]) * done);
                }
            }
            voice.gains = target;
            if voice.pcm.is_empty() {
                voice.playing = false;
                voice.ended = false;
            }
        }
        for sample in out {
            *sample = sample.clamp(-1.0, 1.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::Live;

    fn data(byte: u8) -> Step {
        Step::Decode(vec![byte])
    }

    #[test]
    fn late_packets_are_put_back_in_order() {
        let (mut order, now) = (Order::default(), Instant::now());
        assert_eq!(order.push(0, &[0], now), [data(0)]);
        assert!(order.push(2, &[2], now).is_empty());
        assert_eq!(order.push(1, &[1], now), [data(1), data(2)]);
        assert!(order.push(1, &[1], now).is_empty());
    }

    #[test]
    fn lost_packets_are_concealed_or_skipped() {
        let (mut order, now) = (Order::default(), Instant::now());
        order.push(0, &[0], now);
        for sequence in 2..4 {
            assert!(order.push(sequence, &[9], now).is_empty());
        }
        let steps = order.push(4, &[9], now);
        assert_eq!(steps, [Step::Conceal(1), data(9), data(9), data(9)]);

        for sequence in 100..102 {
            order.push(sequence, &[9], now);
        }
        assert_eq!(order.push(102, &[9], now)[0], Step::Reset);
    }

    #[test]
    fn an_end_lets_everything_out() {
        let (mut order, now) = (Order::default(), Instant::now());
        order.push(7, &[7], now);
        assert!(order.push(9, &[9], now).is_empty());
        assert_eq!(
            order.push(10, &[], now),
            [Step::Conceal(1), data(9), Step::End]
        );
        assert!(order.push(8, &[8], now).is_empty());
        assert_eq!(order.push(0, &[0], now), [data(0)]);
    }

    #[test]
    fn a_count_that_starts_over_is_taken_after_a_pause() {
        let (mut order, now) = (Order::default(), Instant::now());
        order.push(500, &[5], now);
        assert!(order.push(0, &[0], now).is_empty());
        assert_eq!(order.push(1, &[1], now + RESTART), [Step::Reset, data(1)]);
    }

    #[test]
    fn a_voice_waits_for_its_buffer_or_its_end() {
        let mix = Mix::default();
        let mut out = [0.0; 8];
        mix.push(1, Origin::Everywhere, f32::INFINITY, &[0.5; 4], false);
        mix.fill(&mut out);
        assert_eq!(out, [0.0; 8]);
        mix.push(1, Origin::Everywhere, f32::INFINITY, &[], true);
        mix.fill(&mut out);
        assert!(out.iter().all(|&sample| sample > 0.0));
        mix.fill(&mut out);
        assert_eq!(out, [0.0; 8]);
    }

    #[test]
    fn a_voice_that_is_not_drained_stays_short() {
        let mix = Mix::default();
        for _ in 0..100 {
            mix.push(1, Origin::Everywhere, f32::INFINITY, &[0.5; FRAME], false);
        }
        assert!(mix.voices.lock()[&1].pcm.len() <= MAX_BUFFERED);
    }
}
