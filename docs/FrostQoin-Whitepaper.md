# FrostQoin

**A reproducible soundtrack for proof of work**

Finux · Technical white paper · Review draft 1 · 19 December 2026

[Source snapshot](https://github.com/FrosTether/frost-qore/tree/d0bfde8b6e3ce33b202b36243a34683328a8dfad) · d0bfde8b6e3ce33b202b36243a34683328a8dfad

## Abstract

FrostQoin calls each block a track. A miner and an independent listener can turn the same candidate data into the same five minutes of stereo audio. This makes a part of the mining process audible and lets software check a recording byte for byte. RandomX supplies proof of work. A node separately checks that a proposed payment is authorized, that its inputs are available and that issuance stays within the schedule.

The reference software is experimental. This paper describes QTST development rounds and a distinct shared-reward rehearsal. Production activation is disabled. The examples carry no monetary value. This draft is a guide for reviewers and makes no claim of independent certification.

## 1. What the listener can verify

Suppose a musician publishes a WAV and identifies a particular block. A listener with that block can derive the seed, regenerate both halves and compare the samples. A recording with a changed sample fails this comparison even if it sounds identical. A valid recording can also be copied perfectly. Possession of the recording therefore establishes neither ownership of a reward nor participation in mining.

The Finux Sound Lab illustrates stereo synthesis with a constant user-selected offset. Its JavaScript uses floating-point sine functions. Consensus reproduction uses a specified integer table and phase arithmetic. The player cannot produce a valid block by exporting a song.

## 2. The five-minute round

In QTST the node fixes the parent, height, scheduled timestamp, compact target, payout and optional transaction before the work begins. The waveform seed depends on the template and network identity. A successful nonce is unnecessary to derive it.

1. **Mixing, seconds 0–150.** FrostWeaver renders 7,200,000 stereo frames. The node waits for the midpoint on its local monotonic clock and independently checks the first-half sample digest.
2. **Midpoint.** The node supplies 32 fresh bytes. A domain-separated SHA3-256 commitment binds the wave seed, the first-half digest and these bytes to the header. This prevents substituting an unrelated first half while keeping the same checked commitment.
3. **Mastering, seconds 150–300.** Rendering continues while the miner searches for a RandomX proof meeting the target. The second half contributes to the audio receipt. Its digest has a different role from the first-half header commitment.
4. **Settlement.** The node checks the candidate against its network rules. Opening a round creates no reward. A failed or abandoned attempt produces no spendable output. IceLynx can replay the result independently.

The difficulty design uses ASERT with a 300-second target and a 172,800-second half-life. A target interval is a scheduling objective. A receipt alone cannot demonstrate five minutes of human attention, elapsed wall time or unique hardware.

## 3. Sample format and continuity

Each frame consists of two signed 16-bit little-endian samples at 48,000 frames per second. A track contains 14,400,000 frames or 57,600,000 PCM bytes. A conventional 44-byte WAV header brings the file to 57,600,044 bytes. Receipt digests cover the PCM payload.

| Interval in seconds | Stereo signal |
|---|---|
| 0 to 4 | Identical 40 Hz sync in both channels |
| 4 to 77 | Seed-selected carrier with 4.00 Hz offset |
| 77 to 150 | 7.83 Hz offset |
| 150 to 296 | Seed selects 10.10 or 11.11 Hz |
| 296 to 300 | Repeat the opening sync |

The nine carriers are 174, 285, 396, 417, 528, 639, 741, 852 and 963 Hz. The four-second seam contains 192,000 frames and 160 complete cycles. It fits inside the 300 seconds. Two unrelated tracks share that seam, so the parent identifier carries the actual chain link. Muting playback leaves the canonical bytes unchanged.

The FN1 receipt binds network, block identifier, seed and both half-digests. Tape B version 2 also covers both halves because a digest of the common opening second cannot distinguish tracks. Tape B is an archival record. Validators must still check proof, signatures, state transitions and chain membership.

## 4. Issuance in integer atoms

One QOIN equals 100,000,000 atoms. Height zero follows the ordinary subsidy rule with no premine. The first subsidy is 1,337,013,370 atoms, or 13.37013370 QOIN. Each epoch spans 596,364 heights. Integer division rounds down once per epoch.

```python
reward = 1_337_013_370
issued = 0
for epoch in range(73):
    issued += 596_364 * reward
    reward = reward * 758_379 // 1_000_000
assert issued == 3_299_988_909_263_496
assert issued + 11_098_978_495 == 3_300_000_008_241_991
```

Height 43,534,572 has a single terminal allocation of 110.98978495 QOIN. Subsequent subsidies are zero. Full scheduled issuance totals **33,000,000.08241991 QOIN**. Fees redistribute existing atoms. An implementation must reject arithmetic overflow and payouts exceeding the allowed sum. Coinbase maturity is 60 blocks, about five hours at target spacing.

## 5. Shared rewards in OM-REHEARSAL

The rehearsal uses a separate network identity. Its balances do not migrate to a production chain. The allocator tracks at most twelve successive blocks on the selected branch. Each row includes the winning proof and up to 32 lower-difficulty shares. Shares contribute payout weight without adding chainwork.

For a distributable total T, the sealer receives floor(T / 5) as a bonus. The rest goes to the weighted pool. The winner also participates in the pool. Weights for each recipient lock are combined before integer division. Remaining atoms go to the largest fractional remainders, with ties broken by ascending lock bytes.

For example, with 1,337,013,370 atoms and no fees, the bonus is 267,402,674 and the pool is 1,069,610,696. If the winning lock holds three quarters of the window weight and a second lock holds one quarter, the winner receives 1,069,610,696 atoms including the bonus. The second lock receives 267,402,674. Their sum equals the original subsidy.

A reorganization must reconstruct the window from the surviving branch. Reviewers should compare replay from disk with uninterrupted operation and verify that disconnected shares disappear.

## 6. Wallets, trust and open work

Qoin.me manages wallet keys. The reference spending suite uses ML-DSA-65 with suite identifier 0x0101. The output lock binds a domain label, suite and public key using SHA3-256. The repository also contains SLH-DSA adapters. An implemented signature suite alone provides no guarantee of end-to-end quantum security, transaction privacy or secure recovery.

Graysend, stealth addressing and the forward-secret transport transcript remain outside the guarantees of this draft. Treat addresses, balances and network activity as potentially observable. A voice recording, device tone or personal noise signal should never substitute for a spend key. Local control ports belong on trusted machines only.

Before any production decision, reviewers should reproduce the build, compare independent sample implementations, test invalid payments and reward boundaries, exercise competing branches and restart recovery, and review wallet backups and peer handling. Unresolved findings should be published with affected revisions and regression tests.

## 7. Reproduction guide

Use a disposable local checkout, Rust 1.88, Python 3 and NumPy. Inspect the build scripts before running them. The following commands target the reviewed revision.

```sh
git clone https://github.com/FrosTether/frost-qore.git
cd frost-qore
git checkout --detach d0bfde8b6e3ce33b202b36243a34683328a8dfad
cargo build --locked --release -p qoin-tape-b
python3 scripts/test-frostnote.py
cargo test --locked -p qoin-primitives -p qoin-consensus
```

The audio test compares two complete recordings against a Python implementation sharing the integer sine table. It includes altered commitment and corrupted-sample cases. Shared constants limit the independence of that comparison. Record the toolchain, operating system, commit and output when reporting results. These are reviewer instructions, not a report of a completed audit.

### Source map

- [docs/QTST.md](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/docs/QTST.md)
- [docs/FROSTNOTE.md](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/docs/FROSTNOTE.md)
- [docs/FROSTQORE-SUITE.md](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/docs/FROSTQORE-SUITE.md)
- [crates/qoin-primitives/src/monetary.rs](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/crates/qoin-primitives/src/monetary.rs)
- [crates/qoin-consensus/src/rewards.rs](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/crates/qoin-consensus/src/rewards.rs)
- [scripts/test-frostnote.py](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/scripts/test-frostnote.py)
- [LICENSE-MIT](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/LICENSE-MIT)
- [LICENSE-APACHE](https://github.com/FrosTether/frost-qore/blob/d0bfde8b6e3ce33b202b36243a34683328a8dfad/LICENSE-APACHE)

The FN1 format note carries the earlier QTST v4 label. Consult the v5 network guide and the pinned implementation for network-specific validation. A reviewer should record any disagreement before treating a document as a wire specification.
