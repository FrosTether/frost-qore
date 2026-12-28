# Mainnet acceptance checks

Status on 2026-12-28, main at `20480b3`: **mainnet is blocked.** The node refuses every kind of bad block tried here, but the pinned genesis doesn't open and old blocks are cheap to replace.

```bash
cargo build --release --locked --workspace
cargo build --release --locked -p qoin-consensus --example acceptance-chain
python3 scripts/test-mainnet-acceptance.py report.json     # about three minutes
```

It runs on a throwaway, zero-value charter chain, because no QOIN genesis opens today. Mainnet itself pays the whole reward to one miner and has no charter, so repeat these checks on the real genesis once it exists.

## What passes

Two nodes with separate empty stores agree on the network id, genesis, ledger and a signed payment, and come back identical after a restart. Both refuse: a reward one atom too high or too low, broken, altered, wrong-owner and wrong-network signatures, a block from another network, a missing proof of work, an easier difficulty, blocks under 300 s apart, the retired signature suite, an unknown tone, immature coins, overspends and double spends.

## What blocks mainnet

1. **The pinned genesis is refused.** `scripts/rc-genesis.hex` names suite `0x0101` (ML-DSA-65). Consensus has accepted only `0x0104` (ML-DSA-87) since commit `1e643c1`, so `qoin-node DATA PORT QOIN-RC` exits with "header or Merkle mismatch". The mainnet network id also still ends in `/0101`. `scripts/test-mainnet-rc.py` fails for the same reason.
2. **Old blocks are cheap to replace.** A block must come at least 300 s after its parent, and ASERT also aims for 300 s from genesis. The chain can be on time or late, never early, so difficulty can never rise above its starting value of about 8 hashes, however many people mine. In this test 350 to 520 hashes (four runs) on one CPU core replaced 62 blocks and undid a confirmed payment. See "Difficulty only goes down" in [TIMESTAMPS.md](TIMESTAMPS.md). The catch-up rule suggested there ("never ahead of genesis + 300 s × height") would let difficulty recover, but still never rise above the start. That needs blocks that can arrive early, or an ASERT target longer than the minimum gap.

## Rules compared with the December 26 directive

| Directive | Code |
| --- | --- |
| 300-second blocks | 300 s minimum between blocks, so the average is always longer |
| 13.3701337 QOIN first reward | Matches: 1,337,013,370 atoms |
| RandomX | Matches: RandomX v2, upstream test hashes pass |
| ASERT | Present and matches its test vectors, but can only make mining easier (blocker 2) |
| Private by default | Not built. Every payment is public. See [PRIVACY.md](PRIVACY.md) |
| ML-DSA-65 spend signatures | ML-DSA-87 |
| SLH-DSA recovery signatures | Signing code exists, but no wallet or consensus rule uses it |
| X25519 + ML-KEM-768 | fOTR links use X25519 + ML-KEM-1024. FrozenOpus uses ML-KEM-768 |
| Separate wallet, miner, explorer, archive | Wallet, miner and explorer are separate programs. No archive program here |

## Supply

The reward table alone issues 32,999,889.09263496 QOIN over 73 epochs, about 414 years at 300 s a block. One last block then pays a fixed amount to reach the cap:

| Cap | Last block pays |
| --- | --- |
| 33,000,000.08241991 (current code) | 110.98978495 |
| 33,000,000 exactly (pull request 17) | 110.90736504 |

No other block changes. The current cap is written into the mainnet network id, so settle it before making a genesis.
