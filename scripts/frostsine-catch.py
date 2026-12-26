#!/usr/bin/env python3
"""FrostSine catcher: listen to a block's Tape B audio and name its tone.

Usage:
  python3 frostsine-catch.py RECORDING.wav [--tip BLOCK_ID_HEX]
                             [--share NODE_HOST:PORT LOCK_HEX]

Works on the exported WAV or on a phone recording of it playing (any sample
rate, mono or stereo, 16-bit PCM). It finds the 40 Hz FrostSync seconds, then
the Solfeggio carrier and the right-ear offset stage (4, 7.83, 10.1 or
11.11 Hz above the carrier).

--tip       compare the catch with the tone a block id must produce.
--share     after a matching catch, run `frostweaver HOST:PORT LOCK --share`
            so this device mines one shared-reward share for the live block.

What a catch proves: that this audio carries that block's carrier. It does NOT
prove that a person listened, and it cannot mint coins on its own: the carrier
is one of 9 tones and anyone with the block id can compute it. Coins on a
shared network come only from valid RandomX shares; the catch is the step that
starts the share miner. See docs/FROSTSINE-CATCH.md.

Standard library only.
"""
import argparse
import hashlib
import math
import struct
import subprocess
import sys
import wave

CARRIERS = [174, 285, 396, 417, 528, 639, 741, 852, 963]
OFFSETS = [4.0, 7.83, 10.1, 11.11]
SYNC_HZ = 40.0


def read_mono(path):
    with wave.open(path, "rb") as w:
        if w.getsampwidth() != 2:
            raise SystemExit("need 16-bit PCM WAV")
        rate, ch, n = w.getframerate(), w.getnchannels(), w.getnframes()
        raw = w.readframes(n)
    vals = struct.unpack(f"<{len(raw) // 2}h", raw)
    left = vals[0::ch]
    right = vals[1::ch] if ch > 1 else left
    return rate, left, right


def power(samples, rate, freq):
    """Goertzel power of one frequency, normalised by length."""
    k = 2.0 * math.cos(2.0 * math.pi * freq / rate)
    s1 = s2 = 0.0
    for x in samples:
        s1, s2 = x + k * s1 - s2, s1
    return (s1 * s1 + s2 * s2 - k * s1 * s2) / max(1, len(samples)) ** 2


def catch(path, max_seconds=40):
    rate, left, right = read_mono(path)
    seconds = min(len(left) // rate, max_seconds)
    if seconds < 2:
        raise SystemExit("recording too short, need at least 2 seconds")
    sync, tones = [], []
    for s in range(seconds):
        chunk_l = left[s * rate:(s + 1) * rate]
        p_sync = power(chunk_l, rate, SYNC_HZ)
        p_car = [power(chunk_l, rate, f) for f in CARRIERS]
        best = max(range(9), key=lambda i: p_car[i])
        if p_sync > 4 * p_car[best]:
            sync.append(s)
        else:
            tones.append((s, best, p_car[best] / (sum(p_car) or 1)))
    if not tones:
        return {"sync_seconds": sync, "caught": False, "why": "only FrostSync heard, record past the first 4 seconds"}
    votes = [0] * 9
    for _, idx, _ in tones:
        votes[idx] += 1
    carrier = max(range(9), key=lambda i: votes[i])
    confidence = votes[carrier] / len(tones)
    # right ear = carrier + offset; use a 4-second window for 0.25 Hz resolution
    s0 = tones[0][0]
    win = right[s0 * rate:(s0 + min(4, len(tones))) * rate]
    p_off = [power(win, rate, CARRIERS[carrier] + o) for o in OFFSETS]
    stage = max(range(4), key=lambda i: p_off[i])
    return {
        "caught": confidence >= 0.8,
        "carrier_index": carrier,
        "carrier_hz": CARRIERS[carrier],
        "right_offset_hz": OFFSETS[stage],
        "confidence": round(confidence, 2),
        "sync_seconds": sync,
        "tone_seconds": len(tones),
    }


def expected_carrier(block_hex):
    bid = bytes.fromhex(block_hex)
    if len(bid) != 32:
        raise SystemExit("block id must be 32 bytes hex")
    return struct.unpack("<Q", bid[:8])[0] % 9


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("wav")
    ap.add_argument("--tip")
    ap.add_argument("--share", nargs=2, metavar=("NODE", "LOCK"))
    a = ap.parse_args()
    got = catch(a.wav)
    for k, v in got.items():
        print(f"{k}: {v}")
    if not got.get("caught"):
        sys.exit(1)
    if a.tip:
        want = expected_carrier(a.tip)
        match = want == got["carrier_index"]
        print(f"block carrier: {CARRIERS[want]} Hz -> {'MATCH' if match else 'NO MATCH'}")
        if not match:
            sys.exit(2)
    if a.share:
        if not a.tip:
            raise SystemExit("--share needs --tip so the catch is checked against the live block")
        node, lock = a.share
        print(f"caught. mining one share on {node} ...", flush=True)
        sys.exit(subprocess.call(["frostweaver", node, lock, "--share"]))


if __name__ == "__main__":
    main()
