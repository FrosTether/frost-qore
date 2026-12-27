# Fair launch rules

> Historical reference: OM-REHEARSAL-specific economics, not QOIN mainnet issuance. See the [canonical activation path](../README.md).

Status: these run on OM-REHEARSAL, the zero-value test chain. Nothing here launches a coin with value.

## Rewards

| | Rule |
| --- | --- |
| First block | 13.37013370 FQN, the same schedule as every other network here |
| Decline | × 0.758379 every 596,364 blocks (about 5 years 8 months), 73 times |
| Cap | 33,000,000.08241991 FQN, unchanged |
| Miners, including listeners who mine | 65%, by mining work over the last 12 blocks, plus all fees |
| Icelinkers | 20%, by proofs over the last 12 blocks ([VERIFIERS.md](VERIFIERS.md)) |
| AI training | 10%, held by the chain |
| Training validators and security audits | 5%, held by the chain |
| Owner | Nothing. No premine and no developer cut |

The first year issues about 1.41 million FQN (13.37013370 × 105,120 blocks), about 4% of the cap.

## The held 15%

The training and audit parts count as issued, but they are not coins and no key can spend them. They add up from block to block. `reserves` on a node shows both totals.

Paying them out needs a rule that does not exist yet: who may approve a payment, and how many approvals it takes. Until then the coins stay held, so nobody, including the owner, can take them. Consensus never judges AI work, and must not start to: a cheated score may cost the training part, but cannot create coins.

A split does not make anyone a profit. That depends on what the coin buys.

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
