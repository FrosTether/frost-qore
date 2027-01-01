# Mainnet acceptance checks

Status on 2027-01-01: **mainnet is blocked.** The node refuses every kind of bad block tried here. No mainnet genesis is pinned yet, and the open items are listed below.

```bash
cargo build --release --locked --workspace
cargo build --release --locked -p qoin-consensus --example acceptance-chain
python3 scripts/test-mainnet-acceptance.py report.json     # about three minutes
```

It runs on a throwaway, zero-value charter chain, because no QOIN genesis opens today. Mainnet itself pays the whole reward to one miner and has no charter, so repeat these checks on the real genesis once it exists.

## What passes

Two nodes with separate empty stores agree on the network id, genesis, ledger and a signed payment, and come back identical after a restart. Both refuse: a reward one atom too high or too low, broken, altered, wrong-owner and wrong-network signatures, a block from another network, a missing proof of work, an easier difficulty, blocks under 300 s apart, the retired signature suite, an unknown tone, immature coins, overspends and double spends. Difficulty rises when blocks come at the minimum gap.

## What blocks mainnet

Status on 2027-01-01, after the `claude/mainnet-blockers` changes:

1. **No genesis yet.** The old pinned genesis (`scripts/rc-genesis.hex`, suite `0x0101`) is retired and no longer loaded. Mainnet has a new network id and refuses every block 0 until a reviewed genesis is pinned in `MAINNET_GENESIS`. The RC fixture stays only as test data, and the OM and OM-REHEARSAL ids still derive from the retired id (`rc_id()`), so they don't change.
2. **Starting difficulty.** Mainnet's first blocks need about 262,000 hashes each (`0x1e400000`), not 8. The charter test chain in these checks still starts at 8, so the rewrite check above still shows it.
3. **Difficulty rule and id: fixed.** Mainnet now steers like the charter chains (300 s minimum, 330 s aim, one-hour half-life), and its id spells out the exact 33,000,000 cap, that pace, the new start and the ML-DSA-87 suite `0x0104`.
4. **Difficulty ceiling (still open).** Targets can't go below 2^224 (`FLOOR`) and chain work is a `u64`, so a block needs at most about 4.3 billion hashes, roughly 13 million hashes a second across the whole network. Raise both before real miners join.
5. **No split on mainnet (still open).** Mainnet has no charter, so it pays each whole block to one miner: no 65/20/10/5 split, no held AI-training coins and no payout keys. Mainnet needs a charter, or the same rules built in, before the AI reward can exist there.

## Difficulty

Until December 28, ASERT aimed for the same 300 s that is also the minimum gap. A chain could be on time or late but never early, so difficulty could only fall. Charter chains now aim for 330 s, with a one-hour half-life instead of two days. QTST, OM and OM-REHEARSAL keep the old rule and their ids.

A block can be only 30 s early, so difficulty at most doubles every 120 blocks (about 10 hours). With the old two-day half-life that would take 5,760 blocks (about 20 days). In a simulation of five-minute rounds, difficulty caught up with 10 million hashes a round in 8 days, the average then settled at 330 s, and when 90% of miners left, the longest gap was 35 minutes.

**What the 300 s minimum costs.** For the average to be 330 s, about 10 in 11 rounds must succeed, so honest miners do about 2.4 blocks' worth of work for each block that counts. Two winners in one round will be common, and one is dropped. An attacker mining in private wastes nothing, so about 28% of all mining power could overtake the public chain, not the usual 50%. A longer average raises that share. This is worked out on paper, not tested.

## Rules compared with the December 26 directive

| Directive | Code |
| --- | --- |
| 300-second blocks | 300 s minimum between blocks. Charter chains aim for an average of 330 s (owner's choice, December 28) |
| 13.3701337 QOIN first reward | Matches: 1,337,013,370 atoms |
| RandomX | Matches: RandomX v2, upstream test hashes pass |
| ASERT | Matches its test vectors. Rises and falls on charter chains; on the older networks it can only fall |
| Private by default | Not built. Every payment is public. See [PRIVACY.md](PRIVACY.md) |
| ML-DSA-65 spend signatures | ML-DSA-87 |
| SLH-DSA recovery signatures | SLH-DSA-SHAKE-192s recovery keys can replace a spending or payout key ([RECOVERY.md](RECOVERY.md)) |
| X25519 + ML-KEM-768 | fOTR links use X25519 + ML-KEM-1024. FrozenOpus uses ML-KEM-768 |
| Separate wallet, miner, explorer, archive | Wallet, miner and explorer are separate programs. No archive program here |

## Supply

The reward table alone issues 32,999,889.09263496 QOIN over 73 epochs, about 414 years at 300 s a block, or 455 at 330 s. One last block then pays a fixed amount to reach the cap:

| Cap | Last block pays |
| --- | --- |
| 33,000,000 exactly (owner's choice, December 30) | 110.90736504 |
| 33,000,000.08241991 (before) | 110.98978495 |

No other block changed. The mainnet network id still spells out the old cap, so it needs replacing together with the genesis.
