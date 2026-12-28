# FrostQore suite map

frost-qore is the home of the one FrostQoin chain. `main` starts as an unchanged copy of FrosTether/Frostnote main at `0491a62`. This file maps the five December 19 handoff documents against the code, so it is clear what runs, what is partial and what was never recovered.

## Components

| Piece | Where | State |
|---|---|---|
| FrostQore node | `crates/qoin-node` | Runs QDEV, QTST, QOIN-RC (verify only) and OM-REHEARSAL. Full control on loopback. Optional public port for reads, block relay and shares, and peer following (see below). |
| Consensus | `crates/qoin-consensus` | Blocks, spends, `.qoin.me` names, shared 80/20 coinbase over a 12-track window, 60-block maturity. |
| Primitives | `crates/qoin-primitives` | WAVEnote V2 money (`monetary::mainnet`), ASERT 300 s / 172 800 s, 1025-entry quarter-wave LUT, Tape B, QLC4 49-byte recipe, OM.WAV anchor. |
| Proof of work | `crates/qoin-pow`, `vendor/RandomX-2.0.1` | RandomX v2, light and full mode. |
| Crypto | `crates/qoin-crypto` | ML-DSA-87 (0x0104) active; ML-DSA-65 (0x0101) import only; SLH-DSA 0x0102/0x0103 adapters; lock = SHA3-256("QOIN_LOCK_V2" ‖ suite ‖ key). |
| Qoin.me wallet | `apps/qoinlocker`, `crates/qoin-wallet`, `android/` | Desktop/CLI: create, back up, restore, balance, sign spends, register names; takes `HOST:PORT`. Android: creates and recovers a wallet and checks its balance on a node you name. No send on Android yet. |
| FrostWeaver miner | `apps/frostweaver` | CLI and desktop. Part A / Part B rounds, partial-work shares (`--share`). The desktop tab still only connects to QDEV and QTST. |
| IceLynx observer | `apps/icelynx` | Verifies and lists the chain. New here: replays OM-SHARED and OM-REHEARSAL, with per-block shares and reward split. Read-only on shared networks. |
| FrostHum listener app | `apps/frosthum` | Listen-to-mine web app (hum.finux.tech) with its listen server, gateway and block sealer: shares count only while a wallet is playing, each block pays 80% to listeners' shares and 20% to verifier nodes, no owner cut and no fixed payout. 4-second ML-DSA-87 sine wallets made under a picked solfeggio, recorded on every mint. See [apps/frosthum/README.md](../apps/frosthum/README.md). |
| Admin controller | `apps/qoin-admin` | Private, token-protected operator panel and CLI for one node: status, peers, IceLynx health, recent blocks, lookups and "sync now" from configured peers. Loopback only, no keys. See [ADMIN.md](ADMIN.md). |

## What this branch adds

1. **OM-REHEARSAL network.** (Since changed to a 65/20/10/5 split and a new network id: see [FAIR-LAUNCH.md](FAIR-LAUNCH.md).) The shared-reward rules (80% share pool, 20% bonus, 12-track window, 60-block maturity) existed in consensus, but no node could open them. `qoin-node DATA PORT OM-REHEARSAL` now runs them privately on network id `SHA3-256("QOIN/OM-REHEARSAL/v3-fair-launch/zero-value/sine-window-288" ‖ OM id)` with header magic `QOMR`. Its blocks, shares and coins never verify on the OM anchor or QOIN mainnet. This is a new design choice, not recovered history. It now runs the [fair launch rules](FAIR-LAUNCH.md): a 31.33703149 first reward that declines every block, and 20% to [icelinkers](VERIFIERS.md).
2. **Restart and recovery (review blockers 1 and 4).** Reloading stored blocks no longer needs the old QTST receipts folder or a correct clock. A missing receipt is rebuilt from the header time, consensus still checks proof, Part A and 300 s spacing, and an early forged receipt is still refused. Moving a balance to a new machine is: copy the wallet backup and the `.blk` files, then start the node.
3. **Tape B record (review blocker 3).** Record version 1 hashed only the first second, which is the shared 40 Hz sync, so the PCM digest was the same for every seed. Version 2 binds the Part A and Part B digests of the full five minutes. Tape B is not consensus data, so no network id changes. Old tape values will differ after upgrade.
4. **One reward schedule (review blocker 5).** Owner's pick: 13.37013370 over 73 epochs on every network except OM-REHEARSAL, cap 33,000,000.08241991. QTST moves to v5 with a new network id; v4 data is retired and refused.
5. **IceLynx** for the shared networks, and **FrostWeaver `--share`** for any shared network.
6. **SINEd payments (Dec 19, 2026).** A spend signed for SINEing stays valid for 288 blocks (about 24 hours) instead of 3, on QTST and OM-REHEARSAL only. QTST moves to v6 and OM-REHEARSAL to v2 (now v3, merged with the fair launch rules) with new network ids; v5 and rehearsal v1 data are retired. See `docs/SINEING.md`.

## Public port and peers

Two optional settings on `qoin-node`, both refused on QTST and QOIN-RC:

- `QOIN_PUBLIC_ADDR=0.0.0.0:47101` opens a second port that answers only `status get tape balance coins resolve handle qlc reveal share-job share submit verify-job verify pool`. Mining rounds (`template`, `seal`, `finish`) stay on loopback. At most 16 public connections at once. Blocks and shares sent here get the same validation as local ones.
- `QOIN_PEERS=host:port,host:port` makes the node look at each peer's public port every 20 seconds and pull its blocks when the peer's chain has more work.

`icelynx`, `qoinlocker balance/coins/resolve` and `frostweaver ... --share` accept `HOST:PORT` in place of a port. Full block rounds still use the local port.

Not here yet: peer discovery, encryption or authentication on the public port, rate limits beyond the connection cap, and opening a firewall port on the server. The deploy workflow still runs the node on loopback only.

## Still open, needs the owner

- **40 Hz sync inside the Part A commitment (review blocker 2).** The first four seconds of 40 Hz are inside the Part A digest that the header commits to. They are identical for every seed, so they add no entropy and cannot be gamed, but they are part of what a valid block must reproduce. Moving them out needs a new audio commitment and a new network id.
- **Frostnote.** With frost-qore as the home, Frostnote should be frozen or archived so there is one chain.

## Not recovered in the handoff documents

These were described but no formula or source survives. Nothing here invents them.

- Golden-ratio mapping from noise to binaural offset; physical noise capture; projection and collection functions.
- Exact QLC3 byte layout (the code has QLC4, a 49-byte recipe of its own).
- FrostMath round functions (experimental, on `dev/frostmath-wave` in Frostnote).
- Exact share encoding history. The code's rounding is largest remainder, then ascending lock bytes, aggregated before rounding (`crates/qoin-consensus/src/rewards.rs`).
- Graysend, stealth addresses, the PFS/ratchet transcript, and the September Frostchain v2 specification.

Nothing here launches mainnet, creates a genesis for OM or QOIN, or opens a public service.

## Phones and see.finux.tech

- **Qoin.me APK** (Check balance) and **FrostWeaver APK** (listen and mine, connects to Qoin.me) are built by the `android-apks` CI job and uploaded as the `frostqoin-android-apks` artifact. Each build has its own signing key, so Android will refuse to update over an earlier install: back up the wallet (.qme) before uninstalling.
- Both apps need a node with a public port on a shared-reward network. `deploy/frost-qore-rehearsal.service` runs OM-REHEARSAL with public port 47101 next to the existing QOIN-RC node. Not installed by the deploy workflow.
- `deploy/icelynx-web.service` runs `icelynx --http 127.0.0.1:8088 35534`; a Cloudflare Tunnel would publish it as see.finux.tech. Not installed or published yet.

## fOTR v2 links

Any node address can be `fotr://HOST:PORT#FINGERPRINT`. `fotrgate IDENTITY_FILE LISTEN_ADDR UPSTREAM_PORT` puts an fOTR v2 front (ML-KEM-1024 + X25519, forward-secret, deniable) on a node or a FrostHum gateway. See [FOTR.md](FOTR.md).
