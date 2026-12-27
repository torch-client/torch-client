use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(inline_js = r#"
const RATE = 48000;
const PRESKIP = 312;
const CACHE_BYTES = 16 * 1024 * 1024;
const buffers = new Map();
const pending = new Map();
let cached = 0;
const voices = new Map();
const ended = [];
const blocked = new Set();
let ctx = null;

function playBlocked() {
  for (const voice of [...blocked]) voice.play();
}

function context() {
  if (ctx) return ctx;
  const Ctor = globalThis.AudioContext || globalThis.webkitAudioContext;
  if (!Ctor) return null;
  ctx = new Ctor();
  const resume = () => {
    if (ctx.state !== "running") ctx.resume().catch(() => {});
    playBlocked();
  };
  ctx.addEventListener("statechange", () => {
    if (ctx.state === "running") playBlocked();
  });
  for (const type of ["pointerdown", "keydown", "touchend"]) {
    addEventListener(type, resume, { capture: true });
  }
  return ctx;
}

function isCompacted(bytes) {
  return bytes.length >= 4 && bytes[0] === 84 && bytes[1] === 79 && bytes[2] === 80 && bytes[3] === 49;
}

async function decodeCompacted(c, bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 4;
  const frames = view.getUint32(at, true); at += 4;
  const rate = view.getUint32(at, true); at += 4;
  const preskip = view.getUint16(at, true); at += 2;
  const count = view.getUint32(at, true); at += 4;
  const out = new Float32Array(frames + preskip + rate);
  let written = 0;
  let failed = null;
  const decoder = new AudioDecoder({
    output: (data) => {
      const n = Math.min(data.numberOfFrames, out.length - written);
      if (n > 0) {
        data.copyTo(out.subarray(written, written + n), { planeIndex: 0, format: "f32-planar", frameCount: n });
        written += n;
      }
      data.close();
    },
    error: (e) => { failed = e; },
  });
  decoder.configure({ codec: "opus", sampleRate: rate, numberOfChannels: 1 });
  for (let i = 0; i < count; i++) {
    const length = view.getUint32(at, true); at += 4;
    decoder.decode(new EncodedAudioChunk({ type: "key", timestamp: i * 20000, data: bytes.subarray(at, at + length) }));
    at += length;
  }
  await decoder.flush();
  decoder.close();
  if (failed) throw failed;
  const skip = Math.min(preskip, written);
  const length = Math.max(1, Math.min(frames, written - skip));
  const buffer = c.createBuffer(1, length, rate);
  buffer.copyToChannel(out.subarray(skip, skip + length), 0);
  return buffer;
}

function decode(c, bytes) {
  if (isCompacted(bytes)) return decodeCompacted(c, bytes);
  return c.decodeAudioData(bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
}

export function mc_audio_known(key) {
  return buffers.has(key) || pending.has(key);
}

function pcmBytes(buffer) {
  return buffer ? buffer.length * buffer.numberOfChannels * 4 : 0;
}

function remember(key, buffer) {
  const size = pcmBytes(buffer);
  if (buffers.has(key) || size > CACHE_BYTES / 2) return;
  for (const [old, held] of buffers) {
    if (cached + size <= CACHE_BYTES) break;
    buffers.delete(old);
    cached -= pcmBytes(held);
  }
  buffers.set(key, buffer);
  cached += size;
}

function load(key, read) {
  const c = context();
  if (!c) return false;
  const job = read().then((bytes) => decode(c, bytes)).catch((e) => {
    console.warn(`audio: ${key} will not decode`, e);
    return null;
  }).then((buffer) => {
    if (pending.get(key) === job) pending.delete(key);
    remember(key, buffer);
    return buffer;
  });
  pending.set(key, job);
  return true;
}

export function mc_audio_load(key, view) {
  const bytes = view.slice();
  return load(key, async () => bytes);
}

export function mc_audio_load_stored(key, hash) {
  return load(key, async () => new Uint8Array(await (await storedSound(hash)).arrayBuffer()));
}

function soundStore() {
  if (!globalThis.torchSounds) throw new Error("the page keeps no sounds");
  return globalThis.torchSounds;
}

async function storedSound(hash) {
  const blob = await soundStore().get(hash);
  if (!blob) throw new Error(`${hash} is not stored`);
  return blob;
}

export function mc_audio_forget() {
  buffers.clear();
  pending.clear();
  cached = 0;
}

function release(id) {
  const voice = voices.get(id);
  if (!voice) return false;
  voices.delete(id);
  blocked.delete(voice);
  voice.stopped = true;
  try {
    if (voice.source) voice.source.stop();
    voice.gain.disconnect();
    if (voice.pan) voice.pan.disconnect();
  } catch {}
  if (voice.media) {
    voice.media.onended = null;
    voice.media.onerror = null;
    voice.media.pause();
    voice.media.removeAttribute("src");
    URL.revokeObjectURL(voice.url);
  }
  return true;
}

function finish(id) {
  if (release(id)) ended.push(id);
}

function openVoice(c, id, gain, rate, pan, placed) {
  const voice = { source: null, media: null, url: "", play: null, gain: c.createGain(), pan: null, rate, stopped: false };
  voice.gain.gain.value = gain;
  if (placed && c.createStereoPanner) {
    voice.pan = c.createStereoPanner();
    voice.pan.pan.value = pan;
    voice.gain.connect(voice.pan);
    voice.pan.connect(c.destination);
  } else {
    voice.gain.connect(c.destination);
  }
  voices.set(id, voice);
  return voice;
}

export function mc_audio_start(id, key, gain, rate, pan, placed, looped) {
  const c = context();
  if (!c) return false;
  const voice = openVoice(c, id, gain, rate, pan, placed);
  const begin = (buffer) => {
    if (voice.stopped) return;
    if (!buffer) {
      finish(id);
      return;
    }
    const source = c.createBufferSource();
    source.buffer = buffer;
    source.loop = looped;
    source.playbackRate.value = voice.rate;
    source.connect(voice.gain);
    source.onended = () => finish(id);
    source.start();
    voice.source = source;
  };
  const ready = buffers.get(key);
  if (ready !== undefined) {
    begin(ready);
  } else if (pending.has(key)) {
    pending.get(key).then(begin);
  } else {
    begin(null);
  }
  return true;
}

export function mc_audio_stream(id, key, hash, gain, rate, pan, placed) {
  const c = context();
  if (!c) return false;
  const voice = openVoice(c, id, gain, rate, pan, placed);
  const fail = (e) => {
    if (voice.stopped) return;
    console.warn(`audio: ${key} will not play`, e);
    finish(id);
  };
  storedSound(hash).then((blob) => {
    if (voice.stopped) return;
    const media = new Audio();
    voice.media = media;
    voice.url = URL.createObjectURL(blob);
    media.preservesPitch = false;
    media.onended = () => finish(id);
    media.onerror = () => fail(media.error);
    media.src = voice.url;
    media.playbackRate = voice.rate;
    c.createMediaElementSource(media).connect(voice.gain);
    voice.play = () => media.play().then(
      () => blocked.delete(voice),
      (e) => { if (e.name !== "NotAllowedError" && e.name !== "AbortError") fail(e); },
    );
    blocked.add(voice);
    if (c.state === "running") voice.play();
  }).catch(fail);
  return true;
}

export function mc_audio_set(id, gain, rate, pan) {
  const voice = voices.get(id);
  if (!voice) return;
  voice.gain.gain.value = gain;
  voice.rate = rate;
  if (voice.source) voice.source.playbackRate.value = rate;
  if (voice.media && voice.media.playbackRate !== rate) voice.media.playbackRate = rate;
  if (voice.pan) voice.pan.pan.value = pan;
}

export function mc_audio_stop(id) {
  release(id);
}

export function mc_audio_ended() {
  return ended.splice(0);
}

let support = null;
function encoderSupported(bitrate) {
  if (support === null) {
    support = globalThis.AudioEncoder && globalThis.AudioDecoder && globalThis.OfflineAudioContext
      ? AudioEncoder.isConfigSupported({ codec: "opus", sampleRate: RATE, numberOfChannels: 1, bitrate })
          .then((r) => !!r.supported, () => false)
      : Promise.resolve(false);
  }
  return support;
}

function opusPreskip(description) {
  if (!description) return PRESKIP;
  const bytes = ArrayBuffer.isView(description)
    ? new Uint8Array(description.buffer, description.byteOffset, description.byteLength)
    : new Uint8Array(description);
  const magic = "OpusHead";
  if (bytes.length < 12 || [...magic].some((ch, i) => bytes[i] !== ch.charCodeAt(0))) return PRESKIP;
  return bytes[10] | (bytes[11] << 8);
}

async function encodeOpus(original, bitrate, downmix) {
  if (!(await encoderSupported(bitrate))) return null;
  const decoded = await new OfflineAudioContext(1, 1, RATE).decodeAudioData(original.buffer.slice(0));
  const frames = decoded.length;
  let planes = [];
  for (let ch = 0; ch < decoded.numberOfChannels; ch++) planes.push(decoded.getChannelData(ch));
  if (downmix && planes.length > 1) {
    const mono = new Float32Array(frames);
    const scale = 1 / planes.length;
    for (const plane of planes) {
      for (let i = 0; i < frames; i++) mono[i] += plane[i] * scale;
    }
    planes = [mono];
  }
  planes = planes.slice(0, 2);
  const channels = planes.length;

  const packets = [];
  let description = null;
  let failed = null;
  let wake = () => {};
  const encoder = new AudioEncoder({
    output: (chunk, meta) => {
      const bytes = new Uint8Array(chunk.byteLength);
      chunk.copyTo(bytes);
      packets.push(bytes);
      if (!description && meta && meta.decoderConfig && meta.decoderConfig.description) {
        description = meta.decoderConfig.description;
      }
    },
    error: (e) => { failed = e; wake(); },
  });
  encoder.ondequeue = () => wake();
  encoder.configure({ codec: "opus", sampleRate: RATE, numberOfChannels: channels, bitrate: bitrate * channels });
  for (let at = 0; at < frames && !failed; at += RATE) {
    const n = Math.min(RATE, frames - at);
    const block = new Float32Array(n * channels);
    planes.forEach((plane, ch) => block.set(plane.subarray(at, at + n), ch * n));
    const data = new AudioData({
      format: "f32-planar",
      sampleRate: RATE,
      numberOfFrames: n,
      numberOfChannels: channels,
      timestamp: Math.round((at * 1e6) / RATE),
      data: block,
    });
    encoder.encode(data);
    data.close();
    while (!failed && encoder.encodeQueueSize > 8) {
      await new Promise((resolve) => {
        wake = resolve;
        setTimeout(resolve, 50);
      });
    }
  }
  if (failed) throw failed;
  await encoder.flush();
  encoder.close();
  if (failed) throw failed;
  return { frames, channels, preskip: opusPreskip(description), packets };
}

export async function mc_audio_compact(view, bitrate) {
  const original = view.slice();
  const encoded = await encodeOpus(original, bitrate, true);
  if (!encoded) return null;
  const { frames, preskip, packets } = encoded;

  const size = 18 + packets.reduce((sum, p) => sum + 4 + p.length, 0);
  if (size >= original.length) return null;
  const out = new Uint8Array(size);
  const head = new DataView(out.buffer);
  out.set([84, 79, 80, 49], 0);
  head.setUint32(4, frames, true);
  head.setUint32(8, RATE, true);
  head.setUint16(12, preskip, true);
  head.setUint32(14, packets.length, true);
  let at = 18;
  for (const packet of packets) {
    head.setUint32(at, packet.length, true);
    out.set(packet, at + 4);
    at += 4 + packet.length;
  }
  return out;
}

const OGG_CRC = Uint32Array.from({ length: 256 }, (_, n) => {
  let c = n << 24;
  for (let k = 0; k < 8; k++) c = c & 0x80000000 ? (c << 1) ^ 0x04c11db7 : c << 1;
  return c >>> 0;
});

function oggPage(packets, flags, granule, sequence) {
  const lacing = [];
  for (const packet of packets) {
    for (let left = packet.length; left >= 0; left -= 255) lacing.push(Math.min(left, 255));
  }
  const size = packets.reduce((sum, p) => sum + p.length, 0);
  const page = new Uint8Array(27 + lacing.length + size);
  const view = new DataView(page.buffer);
  page.set([79, 103, 103, 83, 0, flags]);
  view.setBigInt64(6, BigInt(granule), true);
  view.setUint32(14, 1, true);
  view.setUint32(18, sequence, true);
  page[26] = lacing.length;
  page.set(lacing, 27);
  let at = 27 + lacing.length;
  for (const packet of packets) {
    page.set(packet, at);
    at += packet.length;
  }
  let crc = 0;
  for (const byte of page) crc = (crc << 8) ^ OGG_CRC[((crc >>> 24) ^ byte) & 255];
  view.setUint32(22, crc >>> 0, true);
  return page;
}

function oggOpus({ frames, channels, preskip, packets: encoded }) {
  const PACKET = 960;
  const packets = encoded.slice(0, Math.ceil((preskip + frames) / PACKET));
  const text = new TextEncoder();
  const head = new Uint8Array(19);
  head.set(text.encode("OpusHead"));
  head[8] = 1;
  head[9] = channels;
  const headView = new DataView(head.buffer);
  headView.setUint16(10, preskip, true);
  headView.setUint32(12, RATE, true);
  const tags = new Uint8Array(21);
  tags.set(text.encode("OpusTags"));
  tags[8] = 5;
  tags.set(text.encode("torch"), 12);

  const pages = [oggPage([head], 2, 0, 0), oggPage([tags], 0, 0, 1)];
  for (let at = 0; at < packets.length;) {
    const start = at;
    let segments = 0;
    while (at < packets.length && at - start < 50) {
      const need = Math.floor(packets[at].length / 255) + 1;
      if (segments + need > 255) break;
      segments += need;
      at++;
    }
    const last = at === packets.length;
    const granule = last ? Math.min(at * PACKET, preskip + frames) : at * PACKET;
    pages.push(oggPage(packets.slice(start, at), last ? 4 : 0, granule, pages.length));
  }
  return new Blob(pages, { type: "audio/ogg" });
}

let oggPlays = null;
function playsOggOpus() {
  if (oggPlays === null) oggPlays = new Audio().canPlayType('audio/ogg; codecs="opus"') !== "";
  return oggPlays;
}

export async function mc_sounds_put(hash, view, bitrate) {
  const original = view.slice();
  let kept = new Blob([original], { type: "audio/ogg" });
  try {
    const encoded = playsOggOpus() ? await encodeOpus(original, bitrate, false) : null;
    const opus = encoded && encoded.packets.length > 0 ? oggOpus(encoded) : null;
    if (opus && opus.size < kept.size) kept = opus;
  } catch (e) {
    console.warn(`audio: ${hash} kept as it came`, e);
  }
  await soundStore().put(hash, kept);
  return kept.size;
}

export async function mc_sounds_set() {
  return soundStore().get("set");
}

export async function mc_sounds_save_set(text) {
  await soundStore().put("set", text);
}

export async function mc_sounds_keys() {
  return soundStore().keys();
}

export async function mc_sounds_remove(keys) {
  if (keys.length) await soundStore().remove(keys);
}

export async function mc_sounds_clear() {
  await soundStore().clear();
}

export function mc_sounds_persist() {
  const storage = navigator.storage;
  if (storage && storage.persist) storage.persist().catch(() => {});
}
"#)]
unsafe extern "C" {
    pub(super) fn mc_audio_known(key: &str) -> bool;
    pub(super) fn mc_audio_load(key: &str, bytes: &[u8]) -> bool;
    pub(super) fn mc_audio_load_stored(key: &str, hash: &str) -> bool;
    pub(super) fn mc_audio_forget();
    pub(super) fn mc_audio_start(
        id: f64,
        key: &str,
        gain: f32,
        rate: f32,
        pan: f32,
        placed: bool,
        looped: bool,
    ) -> bool;
    pub(super) fn mc_audio_stream(
        id: f64,
        key: &str,
        hash: &str,
        gain: f32,
        rate: f32,
        pan: f32,
        placed: bool,
    ) -> bool;
    pub(super) fn mc_audio_set(id: f64, gain: f32, rate: f32, pan: f32);
    pub(super) fn mc_audio_stop(id: f64);
    pub(super) fn mc_audio_ended() -> js_sys::Array;
    pub(super) fn mc_audio_compact(bytes: &[u8], bitrate: u32) -> js_sys::Promise;
    pub(super) fn mc_sounds_put(hash: &str, bytes: &[u8], bitrate: u32) -> js_sys::Promise;
    pub(super) fn mc_sounds_set() -> js_sys::Promise;
    pub(super) fn mc_sounds_save_set(text: &str) -> js_sys::Promise;
    pub(super) fn mc_sounds_keys() -> js_sys::Promise;
    pub(super) fn mc_sounds_remove(keys: js_sys::Array) -> js_sys::Promise;
    pub(super) fn mc_sounds_clear() -> js_sys::Promise;
    pub(super) fn mc_sounds_persist();
}
