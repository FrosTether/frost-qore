# Fair launch rules

> Historical reference: OM-REHEARSAL-specific economics, not QOIN mainnet issuance. See the [canonical activation path](../README.md).

Status: these run on OM-REHEARSAL, the zero-value test chain. Nothing here launches a coin with value.

## Rewards

| | Rule |
| --- | --- |
| First block | 31.33703149 FQN (31.337031492, cut to the 8 decimals the chain stores) |
| Decline | 31.337031492 × e^(−height / 859,973): a little less every block, half after about 5 years 8 months |
| Tail | 0.61803398 FQN a block from height 3,376,265 (about year 32) |
| Cap | 33,000,000.08241991 FQN, unchanged; the tail reaches it about a century later |
| Listeners | 80%, by mining work over the last 12 blocks |
| Icelinkers | 20%, by proofs over the last 12 blocks ([VERIFIERS.md](VERIFIERS.md)) |
| Owner | Nothing. No premine and no developer cut |

The first year issues about 3.1 million FQN, under 12% of what is issued before the tail.

## What "listening" means

FrostWeaver mines only while a block's sound is playing with the volume up. That is a rule of the app. The chain can prove a device did the mining work; it cannot prove that a person listened, and a changed app could mine in silence. No central server decides who is listening.

RandomX favors desktop CPUs, so a computer earns more than a phone. Say so wherever the app is promoted.

## Before any launch with value

- [ ] No sale, presale or swap (FRST, DOGE or other) for this coin.
- [ ] Final source, reproducible builds and the fastest known miner public before block 0.
- [ ] Launch date and time announced at least 14 days ahead.
- [ ] Public test run of at least 7 days, with icelinkers run by people other than the owner.
- [ ] Independent security review of consensus, wallet and network code.
- [ ] Encrypted node connections by default, peer discovery and rate limits.
- [ ] A stated plan for the owner's own mining, so everyone knows which addresses are his.
- [ ] Legal advice on issuing a coin.

## Claims

Fair to say: no premine, open source, quantum-resistant signatures (ML-DSA-87), rewards for listeners and for checking.

Not yet true: private transactions. Addresses and amounts are public, unlike Monero.
