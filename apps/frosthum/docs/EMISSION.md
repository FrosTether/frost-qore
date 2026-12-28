# Irrational block reward (proposal for the test chain)

Status: proposal. FrostQore consensus today pays 13.37013370 QOIN per block with a cap of 33,000,000.08241991. Nothing here changes it until the rule is moved into the node.

## Rule

```
reward(0) = 31.33700000 FQN
reward(n) = max( floor(10^8 × 31.337 × e^(−n / 859,973)) , 0.61803398 )   in FQN, 8 decimals
```

- **Smooth decline, like Monero and Wownero:** the reward drops a little every block instead of halving all at once. It halves every 596,088 blocks, 5 years 8 months at one block per 300 seconds.
- **Irrational every block after the first:** e raised to any nonzero rational power is irrational, so 31.337 × e^(−n/859,973) is irrational for every n ≥ 1. Block 0 is exactly 31.337, the starting reward chosen.
- **Tail, like Monero's 0.6 XMR:** once the curve falls below 1/φ (φ is the golden ratio), every block pays floor(10^8/φ) = 0.61803398 FQN forever. That starts at block 3,376,264, about year 32.

## The one limit

A ledger can only store whole units. FQN has 8 decimals, so each block records the first 8 decimals of its irrational reward, cut off, not rounded. The number behind the reward is irrational; the amount in the wallet is that number to 8 places.

## Supply

About 26.4 million FQN are issued before the tail, then about 65,012 FQN a year. That is below the current 33,000,000.08241991 cap at first, but the tail keeps going, so a fixed cap and this tail cannot both hold. That choice is open.

## Exact digits

`tools/emission.py` computes each reward with 60-digit decimal arithmetic, whose exp is correctly rounded, so every machine gets the same digits. A Rust consensus version must reproduce `python3 tools/emission.py --check`.

| Height | Reward (FQN) |
| --- | --- |
| 0 | 31.33700000 |
| 1 | 31.33696356 |
| 596,088 | 15.66849745 |
| 1,192,176 | 7.83424745 |
| 10,000,000 | 0.61803398 (tail) |
