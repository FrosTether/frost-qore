# Public by default, private by choice

Every FrostQore payment is public today: anyone can see the input, the recipient lock and the amount. That stays the default. Private payments are a plan, not code yet.

## What a payment costs on the chain

| Kind | Size | Notes |
|---|---|---|
| Public ML-DSA-87 payment | 7,333 bytes | 2,592-byte key + 4,627-byte signature + 114 bytes of fields |
| Same with ML-DSA-65 (retired) | 5,375 bytes | |
| Bitcoin-style ECDSA, for scale | about 250 bytes | not quantum-safe |
| Private, STARK-proved (estimate) | 50 to 150 KB | hash-based proof, quantum-safe |
| Private, Zcash Sapling/Orchard | about 2 KB | elliptic-curve proofs: a quantum computer could forge coins |

So quantum-safe signatures already make public payments about 30 times bigger than Bitcoin's, and quantum-safe private payments would be roughly 10 to 20 times bigger again. If every payment were private, the chain would grow 10 to 20 times faster, as you said.

## Options for the private mode, smallest first

1. **Private receiving (stealth addresses).** The payer uses ML-KEM-1024 against the receiver's published key to make a one-time lock that only the receiver can find and spend. About 1.6 KB more per payment. Hides who got paid, not how much. Quantum-safe. Fits the current consensus with a new output type.
2. **Mixing rounds (CoinJoin-style).** Many people put equal amounts into one payment with many outputs. Cheap on the chain, but weaker: it breaks links only inside each round, and it needs a coordinator.
3. **A shielded pool with STARK proofs.** Coins enter the pool publicly, move inside it with hidden sender, receiver and amount, and leave publicly. Strongest privacy, quantum-safe, but each private payment is 50 to 150 KB, proving takes seconds to minutes on a phone, and the set of spent-note markers grows forever.

Zcash-style elliptic-curve proofs are the wrong fit here: a quantum computer could forge private coins without anyone seeing it, which breaks the point of a quantum-safe coin.

A sound order is 1, then 3, with private payments paying a higher fee per byte so the default stays public and the chain stays small.
