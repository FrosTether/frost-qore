# FrostSine catch: listeners join the shared network

Status: proposal plus a working catcher script. No consensus change.

## The idea

Every block's Tape B audio is a pure stereo sine: a Solfeggio carrier picked
from the block id (one of 9 tones) on the left ear, and the same carrier plus
4, 7.83, then 10.1 or 11.11 Hz on the right ear, framed by 4 seconds of 40 Hz
FrostSync at each end. Jacob's shared-node idea: end users play or hear that
WAV, their phone "catches" the FrostSine, and that pulls them into mining the
shared-reward pool, so the network grows from its listeners.

## How it works without breaking the money

1. **Hear.** A node, IceLynx or a speaker plays the live block's WAV.
2. **Catch.** `scripts/frostsine-catch.py` (or the same steps in Qoin.me)
   records a few seconds, skips the 40 Hz sync, finds the carrier and the
   right-ear offset, and checks the carrier against the live tip's block id.
3. **Share.** On a match it starts `frostweaver NODE LOCK --share`: the phone
   mines one low-difficulty RandomX share on the shared network and sends it
   to a shared node.
4. **Paid by the existing rules.** The 80% share pool over the 12-track window
   and the 20% sealer bonus are already in `qoin-consensus` (OM-SHARED and
   OM-REHEARSAL). The catch adds no new coins.

## Why listening alone cannot earn coins

The carrier is one of 9 tones and anyone with the block id can compute it, so
a bot could "catch" every block without a microphone. The phase that carries
more bits from the block id does not survive a speaker and a microphone. So a
catch is an entry step and a sync check, not proof of work and not proof that
a person listened. Shares stay the only thing that pays. Paying for catches
directly would let the cheapest bot farm drain the pool.

## Running it

```
python3 scripts/frostsine-catch.py recording.wav --tip BLOCK_ID_HEX
python3 scripts/frostsine-catch.py recording.wav --tip BLOCK_ID_HEX --share HOST:47101 LOCK_HEX
```

Tested Dec 20 2026 on audio rendered by `scripts/frostnote.py` for three seeds:
the clean 48 kHz stereo file and a simulated phone recording (16 kHz mono,
30% volume, added noise) both caught the right carrier with confidence 1.0.
Not yet tested through a real speaker and microphone.

## Still open

- Qoin.me Android: microphone capture and the same catch, then share mining.
- A public shared node: `deploy/frost-qore-rehearsal.service` (port 47101).
- Virgo (Finux branch `virgo-local`) can run on the same VPS; its governor
  keeps CPU free for qoin-node.
