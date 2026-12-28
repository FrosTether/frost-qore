// SINE4 v3: a wallet that is four seconds of sine tones.
//
// Key: a 32-byte ML-DSA-87 seed (FIPS 204, NIST level 5, the strongest ML-DSA
// set) from the operating system's random generator. The key sound never
// holds the seed in the clear: it holds the seed locked with a 25-word phrase
// (24 random words and a check word, like Monero's 25-word seeds), stretched
// with Argon2id. A stolen, overheard or published key sound cannot be spent
// without the phrase, and the phrase itself carries 264 random bits.
//
// Every wallet is made under a solfeggio its owner picks. That tone opens the
// wallet's sounds and is recorded in them; it never adds or replaces randomness.
//
// Layout at 48 kHz, stereo, 16-bit (192,000 frames, 4.000 s):
//   0.00-0.25 s  the wallet's solfeggio tone
//   0.30 s on    slots of 90 ms: 70 ms of three tones, then 20 ms of silence
// Each slot carries three nibbles n, one per band, at 1000+100n, 3000+100n and
// 5000+100n Hz. The bytes end with SHA3-256(domain || bytes)[0..4]. The right
// channel repeats every tone 40 Hz higher, a 40 Hz binaural beat. Decoders
// read the left channel only.
import { ml_dsa87, sha3_256, argon2idAsync } from './vendor/pq.js';
import { WORDS } from './vendor/words.js';

export const RATE = 48000;
export const SECONDS = 4;
export const FRAMES = RATE * SECONDS;
export const BEAT_HZ = 40;
export const SUITE = 0x0104; // ML-DSA-87 in the FrostQore suite numbering (0x0101 is ML-DSA-65)
// The solfeggio a wallet was made under. Its tone opens the wallet's sounds,
// and its index is the first byte of every wallet sound.
export const SOLFEGGIO = [174, 285, 396, 417, 528, 639, 741, 852, 963];
export const KINDS = {
  key: { domain: 'MQOIN_SINE4_KEY_V3', bytes: 53 },     // tone 1, salt 16, locked seed 32, phrase check 4
  address: { domain: 'MQOIN_SINE4_ADDR_V3', bytes: 33 }, // tone 1, address 32
};
export const toneOf = (body) => SOLFEGGIO[body[0]];
export const ARGON = { t: 3, m: 65536, p: 1, dkLen: 64 }; // the same cost FrostQore wallets use
const SLOT = 0.09, TONE = 0.07, RAMP = 0.005, PRE_END = 0.25, DATA_START = 0.3;
const BANDS = [1000, 3000, 5000], STEP = 100, AMP = 0.27;
const enc = new TextEncoder();

export const hex = (b) => Array.from(b, (x) => x.toString(16).padStart(2, '0')).join('');
export const unhex = (s) => {
  if (!/^([0-9a-f]{2})*$/i.test(s)) throw new Error('not hex');
  return Uint8Array.from(s.match(/../g) || [], (h) => parseInt(h, 16));
};
const concat = (...parts) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) { out.set(p, o); o += p.length; }
  return out;
};
const random = (n) => crypto.getRandomValues(new Uint8Array(n));

export function check(kind, body) {
  return sha3_256(concat(enc.encode(KINDS[kind].domain), body)).slice(0, 4);
}

// ---------- keys and addresses ----------
// FrostQore owner lock: SHA3-256("QOIN_LOCK_V2" || suite || public key).
export function lockOf(publicKey, suite = SUITE) {
  return sha3_256(concat(enc.encode('QOIN_LOCK_V2'), Uint8Array.of(suite >> 8, suite & 255), publicKey));
}
export function walletFromSeed(seed) {
  if (!(seed instanceof Uint8Array) || seed.length !== 32) throw new Error('seed must be 32 bytes');
  const { publicKey } = ml_dsa87.keygen(seed);
  return { publicKey, address: hex(lockOf(publicKey)) };
}
export const newSeed = () => random(32);

// ---------- the 25-word phrase ----------
function checkWord(words24) {
  const h = sha3_256(enc.encode('MQOIN_PHRASE_V1:' + words24.join(' ')));
  return WORDS[((h[0] << 8) | h[1]) & 2047];
}
export function newPhrase() {
  const r = new Uint16Array(24);
  crypto.getRandomValues(r);
  const words = Array.from(r, (v) => WORDS[v & 2047]); // 2048 words, 11 bits each, no bias
  return [...words, checkWord(words)].join(' ');
}
export function normalizePhrase(text) {
  const words = String(text).toLowerCase().trim().split(/\s+/).filter(Boolean);
  if (words.length !== 25) throw new Error(`the phrase has ${words.length} words; it needs all 25`);
  const bad = words.find((w) => !WORDS.includes(w));
  if (bad) throw new Error(`"${bad}" is not one of the phrase words; check its spelling`);
  if (checkWord(words.slice(0, 24)) !== words[24]) throw new Error('the phrase has a typo: its last word does not match the other 24');
  return words.join(' ');
}

async function stretch(phrase, salt) {
  return argon2idAsync(enc.encode(normalizePhrase(phrase)), salt, ARGON);
}
// Returns the 53 bytes a key sound carries. tone is an index into SOLFEGGIO.
export async function lockSeed(seed, phrase, tone) {
  if (!(tone >= 0 && tone < SOLFEGGIO.length)) throw new Error('pick a solfeggio tone for this wallet');
  const salt = random(16), k = await stretch(phrase, salt), t = Uint8Array.of(tone);
  const locked = seed.map((b, i) => b ^ k[i]);
  const tag = sha3_256(concat(k.slice(32), t, salt, locked)).slice(0, 4);
  k.fill(0);
  return concat(t, salt, locked, tag);
}
export async function unlockSeed(body, phrase) {
  const t = body.slice(0, 1), salt = body.slice(1, 17), locked = body.slice(17, 49), k = await stretch(phrase, salt);
  const tag = sha3_256(concat(k.slice(32), t, salt, locked)).slice(0, 4);
  if (!tag.every((v, i) => v === body[49 + i])) { k.fill(0); throw new Error('that phrase does not unlock this wallet'); }
  const seed = locked.map((b, i) => b ^ k[i]);
  k.fill(0);
  return seed;
}

// ---------- sound ----------
const nibbles = (bytes) => Array.from(bytes).flatMap((b) => [b >> 4, b & 15]);
const slotCount = (kind) => Math.ceil(((KINDS[kind].bytes + 4) * 2) / 3);

// Returns [left, right] Float32Arrays, four seconds long.
export function render(kind, body, rate = RATE) {
  if (body.length !== KINDS[kind].bytes) throw new Error(`a ${kind} sound carries ${KINDS[kind].bytes} bytes`);
  if (!(body[0] < SOLFEGGIO.length)) throw new Error('unknown solfeggio tone');
  const ns = nibbles(concat(body, check(kind, body)));
  const n = Math.round(rate * SECONDS);
  const L = new Float32Array(n), R = new Float32Array(n);
  const tone = (start, len, freqs) => {
    const s0 = Math.round(start * rate), m = Math.round(len * rate), ramp = Math.round(RAMP * rate);
    for (let i = 0; i < m; i++) {
      const env = Math.min(1, i / ramp, (m - 1 - i) / ramp), t = i / rate;
      let l = 0, r = 0;
      for (const f of freqs) { l += Math.sin(2 * Math.PI * f * t); r += Math.sin(2 * Math.PI * (f + BEAT_HZ) * t); }
      L[s0 + i] = AMP * env * l;
      R[s0 + i] = AMP * env * r;
    }
  };
  tone(0, PRE_END, [toneOf(body)]);
  for (let k = 0; k < slotCount(kind); k++) {
    const freqs = BANDS.map((base, j) => base + STEP * (ns[3 * k + j] ?? 0));
    tone(DATA_START + k * SLOT, TONE, freqs);
  }
  return [L, R];
}

function power(x, from, to, freq, rate) {
  const c = 2 * Math.cos(2 * Math.PI * freq / rate);
  let s1 = 0, s2 = 0;
  for (let i = from; i < to; i++) { const s = x[i] + c * s1 - s2; s2 = s1; s1 = s; }
  return s1 * s1 + s2 * s2 - c * s1 * s2;
}

function decodeAt(kind, x, o, rate) {
  const want = (KINDS[kind].bytes + 4) * 2, ns = [];
  for (let k = 0; k < slotCount(kind); k++) {
    const a = o + Math.round((DATA_START + k * SLOT + 0.01) * rate);
    const b = o + Math.round((DATA_START + k * SLOT + 0.06) * rate);
    if (a < 0 || b > x.length) return null;
    for (const base of BANDS) {
      let best = 0, bp = -1;
      for (let d = 0; d < 16; d++) { const p = power(x, a, b, base + STEP * d, rate); if (p > bp) { bp = p; best = d; } }
      ns.push(best);
    }
  }
  const bytes = new Uint8Array(want / 2);
  for (let i = 0; i < bytes.length; i++) bytes[i] = (ns[2 * i] << 4) | ns[2 * i + 1];
  const body = bytes.slice(0, -4), sum = check(kind, body);
  return sum.every((v, i) => v === bytes[bytes.length - 4 + i]) && body[0] < SOLFEGGIO.length ? body : null;
}

// x: mono or left-channel samples, any length. Finds the wallet anywhere in a
// recording or a song: at the start, after silence, or at the end of a track.
export function decode(kind, x, rate = RATE) {
  if (x.length < Math.round((SECONDS - 0.3) * rate)) throw new Error('the sound is shorter than 4 seconds');
  const hit = decodeAt(kind, x, 0, rate);
  if (hit) return hit;
  // energy prefix sums, so the preamble score ignores loud music
  const sq = new Float64Array(x.length + 1);
  for (let i = 0; i < x.length; i++) sq[i + 1] = sq[i] + x[i] * x[i];
  // the opening tone is the wallet's own solfeggio, so look for any of the nine
  const a0 = Math.round(0.03 * rate), a1 = Math.round(0.22 * rate);
  const step = Math.round(0.01 * rate), scores = [];
  for (let o = 0; o + a1 <= x.length; o += step) {
    const e = sq[o + a1] - sq[o + a0];
    if (e <= 1e-9) continue;
    let best = 0;
    for (const f of SOLFEGGIO) best = Math.max(best, power(x, o + a0, o + a1, f, rate));
    scores.push([best / (e * (a1 - a0)), o]);
  }
  scores.sort((p, q) => q[0] - p[0]);
  const ms = Math.round(0.001 * rate);
  for (const [, o0] of scores.slice(0, 8)) {
    for (let d = 0; d <= 25; d++) {
      for (const o of d ? [o0 + d * ms, o0 - d * ms] : [o0]) {
        const body = decodeAt(kind, x, o, rate);
        if (body) return body;
      }
    }
  }
  throw new Error(kind === 'key'
    ? 'no mQoin wallet found in this sound (wrong file, or it was cut off or damaged)'
    : 'no mQoin address found in this sound');
}

// A song backup: the song, one second of quiet, then the locked key sound.
export function songWithKey(songChannels, keyBody, rate) {
  const [kl, kr] = render('key', keyBody, rate);
  const gap = Math.round(rate);
  const n = songChannels[0].length + gap + kl.length;
  const L = new Float32Array(n), R = new Float32Array(n);
  L.set(songChannels[0]); R.set(songChannels[1] || songChannels[0]);
  L.set(kl, n - kl.length); R.set(kr, n - kr.length);
  return [L, R];
}

// 16-bit stereo PCM WAV bytes.
export function toWav([L, R], rate = RATE) {
  const n = L.length, buf = new ArrayBuffer(44 + n * 4), v = new DataView(buf);
  const str = (o, s) => [...s].forEach((c, i) => v.setUint8(o + i, c.charCodeAt(0)));
  str(0, 'RIFF'); v.setUint32(4, 36 + n * 4, true); str(8, 'WAVE'); str(12, 'fmt ');
  v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 2, true);
  v.setUint32(24, rate, true); v.setUint32(28, rate * 4, true); v.setUint16(32, 4, true);
  v.setUint16(34, 16, true); str(36, 'data'); v.setUint32(40, n * 4, true);
  const q = (s) => Math.max(-32767, Math.min(32767, Math.round(s * 32767)));
  for (let i = 0; i < n; i++) { v.setInt16(44 + i * 4, q(L[i]), true); v.setInt16(46 + i * 4, q(R[i]), true); }
  return new Uint8Array(buf);
}

// Minimal PCM WAV reader (8/16/24/32-bit int, 32-bit float). Returns the left channel.
export function fromWav(bytes) {
  const v = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag = (o) => String.fromCharCode(...bytes.slice(o, o + 4));
  if (tag(0) !== 'RIFF' || tag(8) !== 'WAVE') throw new Error('not a WAV file');
  let o = 12, fmt = null;
  while (o + 8 <= bytes.length) {
    const id = tag(o), size = v.getUint32(o + 4, true), body = o + 8;
    if (id === 'fmt ') {
      fmt = { format: v.getUint16(body, true), channels: v.getUint16(body + 2, true),
        rate: v.getUint32(body + 4, true), bits: v.getUint16(body + 14, true) };
      if (fmt.format === 0xfffe && size >= 26) fmt.format = v.getUint16(body + 24, true);
    } else if (id === 'data' && fmt) {
      const bps = fmt.bits / 8, frame = bps * fmt.channels;
      const n = Math.floor(Math.min(size, bytes.length - body) / frame), x = new Float32Array(n);
      for (let i = 0; i < n; i++) {
        const p = body + i * frame;
        if (fmt.format === 3 && fmt.bits === 32) x[i] = v.getFloat32(p, true);
        else if (fmt.bits === 16) x[i] = v.getInt16(p, true) / 32768;
        else if (fmt.bits === 24) x[i] = (v.getUint8(p) | (v.getUint8(p + 1) << 8) | (v.getInt8(p + 2) << 16)) / 8388608;
        else if (fmt.bits === 32) x[i] = v.getInt32(p, true) / 2147483648;
        else if (fmt.bits === 8) x[i] = (v.getUint8(p) - 128) / 128;
        else throw new Error('unsupported WAV sample format');
      }
      return { samples: x, rate: fmt.rate };
    }
    o = body + size + (size & 1);
  }
  throw new Error('WAV file has no audio data');
}
