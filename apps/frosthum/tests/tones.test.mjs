import assert from 'node:assert/strict';
import { test } from 'node:test';
import * as T from '../web/tones.js';
import * as M from '../web/miner.js';

test('the RNG picks solfeggio tones and the tangle links blocks end to start', () => {
  const blocks = T.demoBlocks(20, 1_800_000_000_000);
  for (let i = 1; i < blocks.length; i++) {
    const prev = T.plan(blocks[i - 1], blocks[i - 2]), cur = T.plan(blocks[i], blocks[i - 1]);
    assert.ok(T.SOLFEGGIO.includes(cur.body.carrier));
    assert.ok(T.BEATS.includes(cur.body.beat));
    assert.deepEqual(T.at(prev, T.TRACK_SECONDS - 1), T.at(cur, 1) && { ...T.at(prev, T.TRACK_SECONDS - 1) });
    const out = T.at(prev, T.TRACK_SECONDS - 2), into = T.at(cur, 2);
    assert.equal(out.left, into.left);
    assert.equal(out.right, into.right);
    assert.equal(out.beat, T.LINK_BEAT);
  }
});

test('the same block always sounds the same', () => {
  const b = { height: 9, hash: 'ab'.repeat(32) };
  assert.deepEqual(T.plan(b), T.plan({ ...b }));
});

test('miner progress comes only from a real round', () => {
  assert.equal(M.progress({ running: false }), 0);
  assert.equal(M.progress({ running: true, part: 'A', sec: 75 }), 0.25);
  assert.equal(M.progress({ running: true, part: 'B', sec: 150 }), 0.9);
  assert.equal(M.progress({ running: false, block: { hash: 'cd'.repeat(32) } }), 1);
});
