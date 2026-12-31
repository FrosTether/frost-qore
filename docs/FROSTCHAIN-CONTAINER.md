# FrostChain container, version 1

A container holds one block, the fingerprint of its five-minute Soundform, optional signatures, and optional audio as FLAC, Opus or both. Code: `crates/qoin-soundform`. Second implementation of the checks: `scripts/check-frostchain-container.py`.

**It is not a consensus rule.** No node reads containers, and a valid one doesn't show that its block is on a chain, has enough work or paid the right reward. It shows that its parts belong together. Compare the block ID with a node you trust.

```sh
cargo build --release -p qoin-soundform
X=target/release/soundform
$X pack BLOCK.blk block.fcs --flac --opus   # a block file, raw or hex
$X verify block.fcs --block BLOCK_ID        # ID from your own node
$X strip block.fcs small.fcs                # 11 MB of audio becomes 491 bytes
$X audio small.fcs block.flac               # and is made again from the seed
$X key ml-dsa-87 archive.key                # for containers only, never a wallet key
$X sign small.fcs archive.key signed.fcs
python3 scripts/check-frostchain-container.py block.fcs
```

## Layout

Integers are little-endian. `H` is SHA3-256 over the concatenated parts.

| Offset | Bytes | Field |
|---:|---:|---|
| 0 | 4 | `FCSF` |
| 4 | 2 | Version, 1 |
| 6 | 2 | Canonical codec, always 1 (FLAC). Opus is refused here |
| 8 | 2 | Soundform profile, 1 (FrostSync v4) |
| 10 | 2 | Payload kind, 1 (one serialized block) |
| 12 | 4 | Payload length, 1 to 10,240 |
| 16 | 32 | Network ID |
| 48 | 8 | Block height |
| 56 | 32 | Previous block ID |
| 88 | 32 | Block ID |
| 120 | 32 | Wave seed |
| 152 | 32 | `H("FROSTCHAIN/CONTAINER/PAYLOAD/1" ‖ payload)` |
| 184 | 96 | SHA3-256 of the samples of Tape A, Tape B and the continuity segment |

After these 280 bytes:

1. One byte, 1 if the payload follows and 0 if it was pruned, then the payload.
2. One byte, the number of signatures (0 to 4). Each is suite (2 bytes), public key and signature, with lengths fixed by the suite. They are sorted by suite, then key, without repeats.
3. One byte, the number of attachments. Each is codec (2 bytes), length (4 bytes) and data. FLAC comes before Opus, one of each at most, up to 60 MB and 8 MB.
4. `H("FROSTCHAIN/CONTAINER/FILE/1" ‖ everything before)`. This catches damage. Anyone can recompute it.

Any other version, codec, order, length or trailing byte is refused, so a container has exactly one encoding.

## What each hash covers

- **Container ID** = `H("FROSTCHAIN/CONTAINER/ID/1" ‖ the 280 bytes)`. It commits to the block and the samples by hash. Adding or dropping audio, or pruning the block, doesn't change it.
- **PCM fingerprint** = `H("FROSTCHAIN/SOUNDFORM/PCM/1" ‖ profile ‖ the three sample hashes)`. It covers raw signed 16-bit samples only. Two FLAC files with different encoders, compression or tags have the same fingerprint.
- **Signatures** sign `H("FROSTCHAIN/CONTAINER/SIGNATURE/1" ‖ suite ‖ container ID)`.

The fingerprint is a hash of public data. By itself it is not post-quantum security or any other kind, and it proves nothing about who made the file. Signatures do that, and only for a key you already trust.

### Signature suites

The repository's existing numbers: ML-DSA-65 `0x0101`, SLH-DSA-SHAKE-128s `0x0102`, SLH-DSA-SHAKE-192s `0x0103`, ML-DSA-87 `0x0104`. The container takes all four and prefers none. **QOIN's spending suite is still undecided, and this format doesn't decide it.** `qoin-crypto` uses one signing context for everything, so the separation from payments comes from the hashed prefix above. Use a key made only for containers all the same.

## The sound

The samples are the existing FrostSync v4 waveform, unchanged: 48 kHz, stereo, 300 seconds, integer arithmetic only.

| Part | Seconds | Sound |
|---|---|---|
| Tape A | 0 to 148 | 40 Hz until second 4, then this block's tone |
| Tape B | 148 to 296 | The same tone |
| Continuity | 296 to 300 | 40 Hz, the same samples in every track |

The wave seed picks one of the nine solfeggio tones. [FROSTNOTE.md](FROSTNOTE.md) has the arithmetic.

- **148 and 150.** Block headers commit to the first 150 seconds, which consensus calls Part A, and the beat changes at 150 too. The container's 148 + 148 + 4 is another cut of the same samples. The verifier computes both and checks the first against the block header.
- **Continuity** hashes to `5f2899a8…abce5c` for every block, so it can't show which block came before. The previous block ID does that.
- **The dodecahedron** in FrostWeaver is drawn from playback time. It isn't in the container and affects nothing here.
- **Time.** A container doesn't show that 300 seconds passed. It stays valid whichever rule QOIN picks for the gap between blocks.

## Codecs

| | FLAC | Opus |
|---|---|---|
| Use | Canonical samples, archives | Listening, streaming, messages |
| Size, QOIN candidate's first block | 11,024,359 bytes | 1,838,884 bytes |
| Check | Every sample must match | Each second must correlate above 0.95 |
| Evidence of the samples | Yes | **No** |

The FLAC size depends on the encoder. FFmpeg packs the same samples into 10,133,026 bytes, and an earlier test with another seed gave 9,743,385. Raw samples are 57,600,000 bytes.

The Opus check only catches a recording of another block or a broken file. Small changes to an Opus copy can pass it.

## What `verify` reports

- `block_data=matches`: every header field was derived again from the block, and the block header commits to this sound.
- `block_data=pruned`: the block isn't here. The sound still matches the seed, but the network, height, previous ID and block ID are only claims. Rely on them only with a signature you trust or a node.
- `on_chain=not_checked`: always.

QDEV blocks are refused because they don't name their network. A charter chain needs `QOIN_CHARTER`, as elsewhere.

The older detached receipt (`scripts/frostchain-soundform.py`, SHA3-512) still works and is unchanged. It doesn't include the block or signatures.

## Tests

`cargo test --release -p qoin-soundform` and `python3 scripts/test-frostchain-container.py`, both in CI. The vector is `test-vectors/soundform-container-v1.txt`, made from the QOIN candidate's first block, which was never launched. No outside review.
