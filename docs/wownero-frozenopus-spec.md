# Wownero (QOIN) × FrozenOpus: shared specification

This file is the same in `frost-qore` and `FrozenOpus`. It records what the owner asked for and how far each part is. The bytes on the wire are in [fotr-wire-v2.md](fotr-wire-v2.md).

🩷 **Love Always**, for Uncle Larry and Jacob.

| | |
|---|---|
| Commitment | `6214f1318d1aa0656cfbf519369f8a6f5331d223b605bbde3e44ad445d1c7e62` |
| Decoded sound, SHA3-256 | `68df31b182c092536ccf478e483aa4034cc21bba2866ad1bccbff21a04f31744` |
| Made from | `SHA3-256("FROSTCHAIN/LOVE_ALWAYS/v1" ‖ FLAC STREAMINFO MD5 ‖ sample count, 8 bytes big-endian)` |

It covers the decoded sound, never the bytes of the `.flac` file, so changing a tag doesn't change it. `scripts/check-dedication.py` in frost-qore checks a recording against it.

## Rules that don't bend

1. Chat, sessions, sound and AI logs never touch FrostChain consensus or block validation.
2. Private keys are never sent. Scans of a face never go on a chain, and neither do numbers that could rebuild one.
3. The Android signing key is never replaced, and existing `.frostchain` and private WAV identities keep working.
4. No production genesis without the owner's approval. Graysend and lattice RingCT stay off at genesis.
5. Builds run on GitHub-hosted runners only.
6. Sound transport is marked experimental until its recompression tests pass in CI.

## Tones, imprints and GoogleQoins

- Every block plays one of nine tones: 174, 285, 396, 417, 528, 639, 741, 852 or 963 Hz. A block that plays anything else, 432 Hz included, is a **quaron** block and is discarded. An app may play a bio tone alongside; it is never part of a block.
- Everyone imprints one thing: a **bioscan**, or one of the nine tones. Only a blinded hash is public, so nobody can tell which was used. That also means a chain can't check it. The tool that makes the imprint does.
- A **GoogleQoin** is FrostGTA's receipt tying one save to one imprint. It isn't money. **QOIN** exists only on the FrostChain network.

## Layer 1: FrostChain (`frost-qore`)

The most QOIN there can ever be is 33,000,000 exactly. An earlier draft said 33,000,000.08241991; the owner changed it on 2027-01-01.

| Part | State |
|---|---|
| Blocks in a database, no 512-block limit | done |
| Encrypted connections between named nodes | done, not reviewed by an outsider |
| Love Always and an imprint in the genesis charter | done for test charters |
| Production genesis | not made; needs the owner |

## Layer 2: FrozenOpus (also called FCS)

| Part | State |
|---|---|
| ML-KEM-768 + X25519 session shared with Rust | works in tests both ways; no chat screen uses it yet |
| Data in sound that survives recompression | see below |
| FLAC keeps a Wave bit for bit | tested, damaged files refused |
| `name.qoin.me` as the home screen | added to rooms; the name is kept on the phone and not reserved anywhere |
| Timed rekey, authenticated `.destroy` in the shared session | not done |

### Why the sound stays at 96 carriers

An earlier draft asked for 48 carriers below 4 kHz (first bin 25, spacing 3, 586 to 3,891 Hz, Reed-Solomon 255,127, chirp 600 to 3,900 Hz). Both were measured with the same four random 377-byte messages:

| Codec | 96 carriers (in the app) | 48 carriers (the draft) |
|---|---|---|
| AAC 32k | 4 of 4 | 2 of 4 |
| Opus 32k, 24k, 20k | 4 of 4 each | 4 of 4 each |
| Opus 16k | 0 of 4 | 0 of 4 |
| Time in sound | 3.6 s | 3.7 s |

The change would have made things worse and older recordings unreadable, so it wasn't made. Opus at 16k isn't supported by either. A recompressed signed handshake Wave is always refused, because its signature covers every sample; send it as WAV or FLAC.
