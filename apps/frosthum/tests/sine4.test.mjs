import assert from 'node:assert/strict';
import { test } from 'node:test';
import * as S from '../web/sine4.js';

test('fixed seed gives the same ML-DSA-87 address as Rust fips204', () => {
  assert.equal(S.walletFromSeed(new Uint8Array(32).fill(7)).address, 'f53555218a42f622aed4c128ec16acc3f863233f8bf8744433cff1d1cb568f90');
});

test('25-word phrases: generated ones pass, typos and short ones fail', () => {
  const p = S.newPhrase();
  assert.equal(p.split(' ').length, 25);
  assert.equal(S.normalizePhrase('  ' + p.toUpperCase() + ' '), p);
  const w = p.split(' ');
  assert.throws(() => S.normalizePhrase(w.slice(0, 24).join(' ')), /25/);
  w[3] = w[3] === 'abandon' ? 'ability' : 'abandon';
  assert.throws(() => S.normalizePhrase(w.join(' ')), /typo/);
});

test('locked key sound round trip, and the wrong phrase is refused', async () => {
  const seed = S.newSeed(), phrase = S.newPhrase();
  const body = await S.lockSeed(seed, phrase, 2);
  assert.equal(S.toneOf(body), 396);
  assert.notDeepEqual(body.slice(17, 49), seed);            // the seed is never in the sound
  const { samples, rate } = S.fromWav(S.toWav(S.render('key', body)));
  assert.equal(samples.length / rate, 4);
  const back = S.decode('key', samples, rate);
  assert.deepEqual(await S.unlockSeed(back, phrase), seed);
  await assert.rejects(S.unlockSeed(back, S.newPhrase()), /does not unlock/);
});

test('address sound, extra silence and 44.1 kHz', () => {
  const w = S.walletFromSeed(S.newSeed());
  const [L] = S.render('address', Uint8Array.from([8, ...S.unhex(w.address)]), 44100);
  const padded = new Float32Array(L.length + 30000);
  padded.set(L, 12345);
  const got = S.decode('address', padded, 44100);
  assert.equal(S.hex(got.slice(1)), w.address);
  assert.equal(S.toneOf(got), 963);
  assert.throws(() => S.decode('key', padded, 44100));
});

test('every wallet needs a picked solfeggio', async () => {
  await assert.rejects(S.lockSeed(S.newSeed(), S.newPhrase()), /pick a solfeggio/);
  await assert.rejects(S.lockSeed(S.newSeed(), S.newPhrase(), 9), /pick a solfeggio/);
});

test('a damaged recording is rejected, not misread', () => {
  const [L] = S.render('address', Uint8Array.from([0, ...S.newSeed()]));
  for (let i = 14400 + 4320 * 5; i < 14400 + 4320 * 7; i++) L[i] = 0.5 * Math.sin(i * 0.37);
  assert.throws(() => S.decode('address', L), /no mQoin/);
});
