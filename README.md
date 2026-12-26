# FrostQore

The FrostQoin chain: node, FrostWeaver miner, Qoin.me wallet and the Frost.it chain explorer (formerly IceLynx; its binary is still `icelynx`). See [the suite map](docs/FROSTQORE-SUITE.md) for what runs today and what is still open.

**Try it on two computers:** `bash scripts/icelink.sh ADDRESS [OTHER_COMPUTER_IP]` runs a test node, the sine checker and a block maker. The FrostWeaver Android app connects to it, plays each block and mines while it plays. See the [fair launch rules](docs/FAIR-LAUNCH.md).

**Rehearse the first block:** [docs/GENESIS.md](docs/GENESIS.md) makes a throwaway genesis WAV on a chosen solfeggio tone, on a private test chain.

**Carry chat messages:** [docs/RELAY.md](docs/RELAY.md) describes the Qore relay, which passes sealed Frozen Messenger messages from node to node.

Private rehearsal of the shared-reward rules: `qoin-node DATA_DIR PORT OM-REHEARSAL`, then `frostweaver PORT LOCK --share HZ` (HZ: the solfeggio the payout wallet was made under) and `icelynx PORT`. Zero value, loopback only.

**FrozenOpus (separate zero-value experiment):** one-time rotating keys, optional private payments, nodes linked by Opus packets, and private AI prompts. See [docs/FROZEN-OPUS.md](docs/FROZEN-OPUS.md). It has its own network and shares no coins with QOIN.

## Frostnote Protocol

## QOIN candidate setup

Running Frost-Qore or IceLynx, relaying blocks and hosting Soundforms help propagate and independently verify QOIN. On the QOIN-RC profile, operators receive no payout, balance, privileges or future reward claim. (On the OM-REHEARSAL test chain, operators who check each block's sine share 20% of the reward: [icelinkers](docs/VERIFIERS.md).) A miner can earn only the normal reward for an accepted block.

The QOIN-RC profile is for verification only. Its disposable proof fixture has no monetary value. Production activation is disabled. Cloudzy is the intended first host. The supplied systemd unit runs under a dynamic non-root account and has no automatic install target. RPC is loopback only. Do not expose it or enable this candidate as a public service.

Run `cargo build --release --locked -p qoin-node -p qoinlocker -p icelynx -p frostweaver` and `python3 scripts/test-mainnet-rc.py`. Copy `scripts/qoinlocker-ui.py` beside qoinlocker for desktop use with Python 3 and Tk. Only FMQRC001 candidate exports are supported. Use disposable keys. The Android preview stores only a public ID.

## Development network

**Finux QOIN is the first Frostnote reference implementation.** A candidate block determines a stereo sine wave. A digest of the first half of that waveform becomes part of the header miners solve. Anyone with the accepted block can reconstruct the full five-minute recording without downloading audio from the miner.

This repository carries forward the WAVEnote QTST development network, now v5 with the single 13.37013370 schedule. The v4 network and audio commitment domains are new; the header wire format is unchanged. Start with fresh test data. Test coins have no monetary value. Mainnet is disabled. Run only on a trusted local machine.

| Round | What happens | What a verifier can check |
| --- | --- | --- |
| A · 0–150 s | Generate 7,200,000 stereo frames from the candidate | Reproduce the samples from the template |
| Midpoint | Bind the first digest, seed and fresh node salt | Recompute the header commitment |
| B · 150–300 s | Continue the waveform while searching RandomX nonces | Verify the proof and reconstruct the remaining samples |
| Settlement | A successful local round can issue a reward | Check the payment and compare a WAV against the block |

FrostSync uses identical direct 40 Hz stereo PCM in the first and final four seconds. The body uses 4.00 Hz, 7.83 Hz, then a seed-selected 10.10 or 11.11 Hz binaural offset. The sync is not mint authority. Device witness audio, FrostTuner and FrostNoise are separate signed observations, not canonical block PCM.

The initial subsidy is **13.37013370 QOIN** on every network. The cap is **33,000,000.08241991 QOIN**. Coinbase maturity is 60 blocks. Playback is optional. Muting changes no bytes.

## Try the waveform without mining

Use Rust 1.88, Python 3 and NumPy. From the repository root, run

```sh
cargo build --locked --release -p qoin-tape-b
python3 scripts/test-frostnote.py
```

The tests render two full-length WAVs in temporary storage and check them against an independent Python implementation using the same integer sine table. They also test a changed commitment and corrupted samples. No wallet or audio output is required.

For an existing QTST block and IceLynx export, run

```sh
python3 scripts/frostnote.py --block /path/to/block.blk /path/to/export.wav
```

The FN1 receipt identifies the exact block and both audio halves. It does not validate spend signatures, difficulty, elapsed time or chain membership. See [Frostnote specification](docs/FROSTNOTE.md), [network rules](docs/QTST.md), [issuance and implementation limits](docs/PROTOCOL.md) and [related projects](docs/COMPARISON.md).

## Run the local QOIN network

```sh
QOIN_DESKTOP=1 bash scripts/build-linux.sh
bash start.sh
```

Stop old nodes first. The launcher verifies packaged checksums when present and starts two loopback nodes plus the desktop. For OpenGL try `QOIN_GL=1 bash start.sh`. Only use test credentials on a trusted local Linux machine.

## First round

1. Open QoinLocker. Create a test wallet or open an existing encrypted wallet by its full path. The new test ledger starts at zero. Old balances and name records do not migrate.
2. Select FrostWeaver and Start mining, or use Register and mine in QoinLocker. Registration and payments each use a full mining round. One node accepts one active job. Starting a second job on that node replaces the pending challenge.
3. Watch Part A write the waveform for 150 seconds. Part B then searches for a RandomX solution while generating another 150 seconds. An early solution remains pending until both phases finish. Stopping, restarting, losing the tip or failing to solve earns nothing. Restarting a job begins Part A again.
4. After acceptance, IceLynx can export the five-minute WAV. Listening is optional. Start playback with the volume low. The desktop displays chain issuance separately from your available and immature wallet balances. The initial subsidy is 13.37013370 QOIN. Maturity remains 60 blocks.

QTST v4 is zero-value development software. The two local nodes share an admission clock directory. The launcher automatically relays blocks. The default data directory is ~/.local/share/finux-qoin/QTST-v5 unless XDG_DATA_HOME is set. Never import old block files. The local ports are unauthenticated. See docs/QTST.md for protocol limits and docs/QOIN-ME.md for names and backup.

## Verification

Run `bash scripts/test-transfer.sh` for an isolated test with disposable credentials and a real five-minute round. Do not close the test early. It uses temporary data and does not fund your wallet. The older QDEV harness uses accelerated time for regression tests only.

For source builds use Rust 1.88, CMake, a C++ compiler and standard Linux desktop development dependencies. Run `QOIN_DESKTOP=1 bash scripts/build-linux.sh`, then `bash scripts/test-workspace.sh`.
