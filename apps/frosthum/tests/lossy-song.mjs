// Song backup through lossy codecs: a 60 s synthetic "song" with the locked key
// at the end, encoded with ffmpeg as MP3, Opus and AAC, then decoded and unlocked.
// Run: node apps/frosthum/tests/lossy-song.mjs   (needs ffmpeg)
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import * as S from '../web/sine4.js';

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'mqoin-lossy-'));
const rate = 48000, secs = 60, n = rate * secs;
const L = new Float32Array(n), R = new Float32Array(n);
let seedState = 1;
const rnd = () => ((seedState = (seedState * 1103515245 + 12345) >>> 0) / 2 ** 32) * 2 - 1;
const chords = [[220, 277, 330], [196, 247, 294], [174, 220, 262], [247, 311, 370]];
for (let i = 0; i < n; i++) {
  const t = i / rate, c = chords[Math.floor(t / 2) % 4];
  let s = 0;
  for (const f of c) s += Math.sin(2 * Math.PI * f * t) + 0.4 * Math.sin(4 * Math.PI * f * t);
  const kick = Math.exp(-((t % 0.5) * 18)) * Math.sin(2 * Math.PI * 55 * t);
  L[i] = 0.15 * s + 0.5 * kick + 0.05 * rnd();
  R[i] = 0.15 * s + 0.5 * kick + 0.05 * rnd();
}
const seed = S.newSeed(), phrase = S.newPhrase();
const body = await S.lockSeed(seed, phrase, 6);
const song = S.songWithKey([L, R], body, rate);
const wav = path.join(dir, 'song.wav');
fs.writeFileSync(wav, S.toWav(song, rate));
const codecs = [
  ['mp3 128k', ['-c:a', 'libmp3lame', '-b:a', '128k'], 'mp3'],
  ['mp3 64k', ['-c:a', 'libmp3lame', '-b:a', '64k'], 'mp3'],
  ['opus 64k', ['-c:a', 'libopus', '-b:a', '64k'], 'opus'],
  ['opus 32k', ['-c:a', 'libopus', '-b:a', '32k'], 'opus'],
  ['aac 128k', ['-c:a', 'aac', '-b:a', '128k'], 'm4a'],
  ['mp3 128k at 44.1 kHz', ['-ar', '44100', '-c:a', 'libmp3lame', '-b:a', '128k'], 'mp3'],
];
let failed = 0;
for (const [name, args, ext] of codecs) {
  const enc = path.join(dir, `song.${ext}`), back = path.join(dir, 'back.wav');
  execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', wav, ...args, enc]);
  execFileSync('ffmpeg', ['-y', '-loglevel', 'error', '-i', enc, '-c:a', 'pcm_s16le', back]);
  try {
    const { samples, rate: r } = S.fromWav(new Uint8Array(fs.readFileSync(back)));
    const got = await S.unlockSeed(S.decode('key', samples, r), phrase);
    const ok = S.hex(got) === S.hex(seed);
    console.log(`${ok ? 'PASS' : 'FAIL'} ${name}`);
    if (!ok) failed++;
  } catch (e) {
    console.log(`FAIL ${name}: ${e.message}`);
    failed++;
  }
}
fs.rmSync(dir, { recursive: true, force: true });
process.exit(failed ? 1 : 0);
