# Fair launch rules

> Historical reference: OM-REHEARSAL-specific economics, not QOIN mainnet issuance. See the [canonical activation path](../README.md).

Status: these run on OM-REHEARSAL, the zero-value test chain. Nothing here launches a coin with value.

## Rewards

| | Rule |
| --- | --- |
| First block | 13.37013370 FQN, the same schedule as every other network here |
| Decline | × 0.758379 every 596,364 blocks (about 5 years 8 months), 73 times |
| Cap | 33,000,000 FQN |
| Miners, including listeners who mine | 65%, by mining work over the last 12 blocks, plus all fees |
| Icelinkers | 20%, by proofs over the last 12 blocks ([VERIFIERS.md](VERIFIERS.md)) |
| AI training | 10%, held by the chain |
| Training validators and security audits | 5%, held by the chain |
| Owner | Nothing. No premine and no developer cut |

The first year issues about 1.41 million FQN (13.37013370 × 105,120 blocks), about 4% of the cap.

## The held 15%

The training and audit parts count as issued, but no single key can spend them. They add up from block to block. `reserves` on a node shows both totals.

Paying them out takes two of three keys (owner's choice, Jan 1 2027):

- **The keys** are named in a test chain's [charter](GENESIS.md#payout-keys), so they are fixed from block 0 and can't be swapped. A chain that names none, such as OM-REHEARSAL, holds the coins for good.
- **An approval** is a signed record in a block: training or audit, an address and an amount. The second approval of the same payout pays it. The coins can be spent 60 blocks later, like mined ones.
- **Limits.** A payout can't exceed what is held. One key counts once. An approval lapses after 2,016 blocks (7 days), or when that part makes another payout. Approving something else replaces a key's earlier approval.
- **Public.** `payouts` on a node lists standing approvals and payouts.

What it can't do: show that three keys belong to three people, or that a payout was deserved. Any two holders together can take everything held, so one person with two keys can pay out alone. If two of the keys are lost, the coins are stuck. The keys only pay out the held coins: they can't spend anyone's wallet or change the code or the rules. A block carries one payment, approvals pay no fee, and a miner may leave one out. Consensus never judges AI work, and must not start to: a cheated score may cost the training part, but cannot create coins.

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
