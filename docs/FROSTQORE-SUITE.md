# FrostQore suite map

frost-qore is the home of the one FrostQoin chain. `main` starts as an unchanged copy of FrosTether/Frostnote main at `0491a62`. This file maps the five December 19 handoff documents against the code, so it is clear what runs, what is partial and what was never recovered.

## Components

| Piece | Where | State |
|---|---|---|
| FrostQore node | `crates/qoin-node` | Runs QDEV, QTST, QOIN-RC (verify only) and, new here, OM-REHEARSAL. Loopback RPC only. No public peer-to-peer transport yet. |
| Consensus | `crates/qoin-consensus` | Blocks, spends, `.qoin.me` names, shared 80/20 coinbase over a 12-track window, 60-block maturity. |
| Primitives | `crates/qoin-primitives` | WAVEnote V2 money (`monetary::mainnet`), ASERT 300 s / 172 800 s, 1025-entry quarter-wave LUT, Tape B, QLC4 49-byte recipe, OM.WAV anchor. |
| Proof of work | `crates/qoin-pow`, `vendor/RandomX-2.0.1` | RandomX v2, light and full mode. |
| Crypto | `crates/qoin-crypto` | ML-DSA-65 (0x0101) active; SLH-DSA 0x0102/0x0103 adapters; lock = SHA3-256("QOIN_LOCK_V2" ‖ suite ‖ key). |
| Qoin.me wallet | `apps/qoinlocker`, `crates/qoin-wallet`, `android/` | Desktop/CLI: create, back up, restore, balance, sign spends, register names. Android: creates and recovers a wallet ID only, no balance or send yet. |
| FrostWeaver miner | `apps/frostweaver` | CLI and desktop. Part A / Part B rounds, partial-work shares (`--share`). The desktop tab still only connects to QDEV and QTST. |
| IceLynx observer | `apps/icelynx` | Verifies and lists the chain. New here: replays OM-SHARED and OM-REHEARSAL, with per-block shares and reward split. Read-only on shared networks. |

## What this branch adds

1. **OM-REHEARSAL network.** The shared-reward rules (13.37013370 first subsidy, 80% share pool, 20% sealer bonus, 12-track window, 60-block maturity) existed in consensus, but no node could open them. `qoin-node DATA PORT OM-REHEARSAL` now runs them privately on network id `SHA3-256("QOIN/OM-REHEARSAL/v1/zero-value" ‖ OM id)` with header magic `QOMR`. Its blocks, shares and coins never verify on the OM anchor or QOIN mainnet. This is a new design choice, not recovered history.
2. **Restart and recovery (review blockers 1 and 4).** Reloading stored blocks no longer needs the old QTST receipts folder or a correct clock. A missing receipt is rebuilt from the header time, consensus still checks proof, Part A and 300 s spacing, and an early forged receipt is still refused. Moving a balance to a new machine is: copy the wallet backup and the `.blk` files, then start the node.
3. **Tape B record (review blocker 3).** Record version 1 hashed only the first second, which is the shared 40 Hz sync, so the PCM digest was the same for every seed. Version 2 binds the Part A and Part B digests of the full five minutes. Tape B is not consensus data, so no network id changes. Old tape values will differ after upgrade.
4. **IceLynx** for the shared networks, and **FrostWeaver `--share`** for any shared network.

## Still open, needs the owner

- **40 Hz sync inside the Part A commitment (review blocker 2).** The first four seconds of 40 Hz are inside the Part A digest that the header commits to. They are identical for every seed, so they add no entropy and cannot be gamed, but they are part of what a valid block must reproduce. Moving them out needs a new audio commitment and a new network id.
- **One reward schedule (review blocker 5).** QDEV/QTST pay 13.37082420 over 36 epochs (`monetary.rs`); the mainnet module, OM and OM-REHEARSAL pay 13.37013370 over 73 epochs. Both reach the same cap, 33,000,000.08241991 QOIN. The Finux versions were not compared here.
- **Frostnote.** With frost-qore as the home, Frostnote should be frozen or archived so there is one chain.

## Not recovered in the handoff documents

These were described but no formula or source survives. Nothing here invents them.

- Golden-ratio mapping from noise to binaural offset; physical noise capture; projection and collection functions.
- Exact QLC3 byte layout (the code has QLC4, a 49-byte recipe of its own).
- FrostMath round functions (experimental, on `dev/frostmath-wave` in Frostnote).
- Exact share encoding history. The code's rounding is largest remainder, then ascending lock bytes, aggregated before rounding (`crates/qoin-consensus/src/rewards.rs`).
- Graysend, stealth addresses, the PFS/ratchet transcript, and the September Frostchain v2 specification.

Nothing here launches mainnet, creates a genesis for OM or QOIN, or opens a public service.
