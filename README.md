# FrostQore

Canonical FrostQoin source: node, FrostWeaver miner, Qoin.me wallet, IceLynx observer, and Qore relay. [Component inventory](docs/FROSTQORE-SUITE.md). Older Frostnote and alternate OM/GENESIS-TEST documentation is historical, not a production launch recipe.

## Mainnet activation

Activation engineering has begun. The current build remains **QOIN-RC, verification only**. Do not relabel or fund its disposable genesis. Running a node or IceLynx alone creates no coins.

Locked mainnet monetary rules (see `crates/qoin-primitives/src/monetary.rs`):

- Initial subsidy: 13.37013370 QOIN (1,337,013,370 atoms).
- Cap: 33,000,000.08241991 QOIN; no premine.
- Target block spacing: 300 seconds; RandomX and scheduled ASERT adjustment.
- Coinbase maturity: 60 blocks.
- Soundform is independently reconstructed from block data; audio playback does not authorize issuance.
- Adaptive, opt-in Frozen Intelligence workloads do not change this issuance schedule.

Run the read-only preflight from the repository root:

```sh
python3 scripts/mainnet-preflight.py
```

Exit 2 means review or implementation is still required. Exit 1 means a locked source rule or fixture check failed. Neither status launches a node. A monetary pass is not mainnet readiness. Preflight also reports the pinned fixture's header suite independently of the monetary audit; a compatible suite alone is not full genesis validation.

Production release order: distinct genesis/network charter; durable chain storage; authenticated peer sync; independent two-node validation including reorg and restart; wallet recovery and matured send/receive; post-quantum and private-transaction security review; signed releases and explicit activation authorization. No production deployment is performed by the preflight.

## Development and historical references

- [Suite inventory](docs/FROSTQORE-SUITE.md) — [read-only block store recovery](docs/STORAGE-RECOVERY.md)
- [Frostnote waveform](docs/FROSTNOTE.md), [QOIN wallet](docs/QOIN-ME.md), [fOTR](docs/FOTR.md)
- [Historical development protocol](docs/PROTOCOL.md), [historical genesis rehearsal](docs/GENESIS.md), [OM rehearsal rules](docs/FAIR-LAUNCH.md)

Use isolated data and disposable keys for internal verification. Preserve existing wallet backups, ledgers and history; do not reuse candidate fixtures or experiment keys for mainnet. Nothing in this README publishes a production endpoint.
