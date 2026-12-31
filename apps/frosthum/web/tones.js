// Block tracks: every block becomes a five-minute stereo track.
//
// The block hash is the random number generator. SHA3-256 of the hash picks
// a solfeggio carrier and a binaural beat for the body of the track. The
// first and last four seconds are the "tangle": a block's last four seconds
// are the same sine as the next block's first four seconds, with a 40 Hz
// binaural beat, so the chain plays as one unbroken piece.
import { sha3_256 } from './vendor/pq.js';

export const SOLFEGGIO = [174, 285, 396, 417, 528, 639, 741, 852, 963];
export const BEATS = [4.0, 7.83, 10.1, 11.11]; // the FrostQore body offsets
export const LINK_BEAT = 40;
export const TRACK_SECONDS = 300;
export const LINK_SECONDS = 4;
const enc = new TextEncoder();

function draw(domain, hashHex) {
  const h = enc.encode(domain + ':' + hashHex.toLowerCase());
  return sha3_256(h);
}

// The link that joins block `hashHex` to whatever block comes after it.
export function linkAfter(hashHex) {
  const r = draw('MQOIN_LINK_V1', hashHex);
  return { carrier: SOLFEGGIO[r[0] % SOLFEGGIO.length], beat: LINK_BEAT };
}

// blocks: [{height, hash}] in height order. Returns a plan per block.
export function plan(block, previous) {
  const r = draw('MQOIN_BODY_V1', block.hash);
  const carrier = SOLFEGGIO[r[0] % SOLFEGGIO.length];
  const beat = BEATS[r[1] % BEATS.length];
  return {
    height: block.height,
    hash: block.hash,
    intro: previous ? linkAfter(previous.hash) : { carrier, beat: LINK_BEAT },
    body: { carrier, beat },
    outro: linkAfter(block.hash),
    title: `Block ${block.height} · ${carrier} Hz · ${beat} Hz beat`,
  };
}

// What the left and right ears hear at second t of a track.
export function at(p, t) {
  const part = t < LINK_SECONDS ? p.intro : t >= TRACK_SECONDS - LINK_SECONDS ? p.outro : p.body;
  return { left: part.carrier, right: part.carrier + part.beat, beat: part.beat, carrier: part.carrier,
    section: part === p.intro ? 'tangle in' : part === p.outro ? 'tangle out' : 'body' };
}

// Plays a plan through Web Audio, starting at offset seconds.
export class BlockVoice {
  constructor(ctx, out) {
    this.ctx = ctx;
    this.gain = ctx.createGain();
    this.gain.gain.value = 0;
    const merge = ctx.createChannelMerger(2);
    this.l = ctx.createOscillator();
    this.r = ctx.createOscillator();
    this.l.connect(merge, 0, 0);
    this.r.connect(merge, 0, 1);
    merge.connect(this.gain).connect(out);
    this.l.start(); this.r.start();
  }
  play(p, offset, level = 0.25) {
    const { ctx } = this, now = ctx.currentTime;
    const set = (param, v, when) => param.setValueAtTime(v, Math.max(now, when));
    for (const osc of [this.l, this.r]) osc.frequency.cancelScheduledValues(now);
    this.gain.gain.cancelScheduledValues(now);
    const sections = [[0, p.intro], [LINK_SECONDS, p.body], [TRACK_SECONDS - LINK_SECONDS, p.outro]];
    for (const [start, part] of sections) {
      const when = now + start - offset;
      if (start + (part === p.body ? TRACK_SECONDS - 2 * LINK_SECONDS : LINK_SECONDS) <= offset) continue;
      set(this.l.frequency, part.carrier, when);
      set(this.r.frequency, part.carrier + part.beat, when);
    }
    this.gain.gain.setValueAtTime(this.gain.gain.value, now);
    this.gain.gain.linearRampToValueAtTime(level, now + 0.5);
  }
  stop() {
    const now = this.ctx.currentTime;
    this.gain.gain.cancelScheduledValues(now);
    this.gain.gain.setValueAtTime(this.gain.gain.value, now);
    this.gain.gain.linearRampToValueAtTime(0, now + 0.3);
  }
  setLevel(level) {
    const now = this.ctx.currentTime;
    this.gain.gain.cancelScheduledValues(now);
    this.gain.gain.linearRampToValueAtTime(level, now + 0.2);
  }
}

// Offline demo blocks so the app works with no node: one block every 300 s.
export function demoBlocks(count = 12, now = Date.now()) {
  const tip = Math.floor(now / 1000 / TRACK_SECONDS);
  const out = [];
  for (let h = tip - count + 1; h <= tip; h++) {
    const hash = Array.from(sha3_256(enc.encode('MQOIN_DEMO_BLOCK_V1:' + h)), (b) => b.toString(16).padStart(2, '0')).join('');
    out.push({ height: h, hash, demo: true });
  }
  return out;
}
