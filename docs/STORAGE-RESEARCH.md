# Storing less: research

Research, not approved rules. Nothing here is in consensus. Sizes come from this repository's formats on December 28, 2026; a year is 105,120 blocks at 300 seconds.

**Short version:** never store or send the audio, because 32 bytes rebuild it. After that, signatures are nearly all of what is left. Dropping them later needs a change to the block format, which is cheap before QOIN has a genesis and hard afterwards.

## Where the bytes go

| Kept for every block | Bytes | A year |
|---|---:|---:|
| Raw audio | 57,600,000 | 6.05 TB |
| FLAC (best measured) | 9,743,385 | 1.02 TB |
| Opus | 1,838,884 | 193 GB |
| One private payment proof (about 134 KB, FrozenOpus) | 134,000 | 14.1 GB |
| Block with one ML-DSA-87 payment | 7,509 | 789 MB |
| Block with one ML-DSA-65 payment | 5,551 | 584 MB |
| The same payment without key and signature | 290 | 30 MB |
| Empty block | 176 | 18.5 MB |
| Container around a block, no audio | +315 | +33 MB |

## 1. Audio: rebuild it

The whole track follows from the 32-byte wave seed, which follows from the block. Rebuilding and hashing all 300 seconds takes about half a second on one core. So nodes should keep no audio, containers should travel without it, and a player should make it on demand. `soundform strip` and `soundform audio` do this now.

**A cost to know about:** a node rebuilds Part A for every block it checks. That is 0.14 seconds, or about 4 hours for each year of chain, on one core here, before RandomX. It can run in parallel, because each block's sound is independent.

## 2. Pruning

- **What can go.** A payment with ML-DSA-87 is 7,333 bytes, and 7,219 of them are the key and signature. Once a payment is deeply buried, a node needs the signature only to convince newcomers. Monero does the same with ring signatures: a pruned node keeps a random eighth of that data and serves it to others, for [about two thirds less storage](https://getmonero.org/resources/moneropedia/pruning.html).
- **What blocks it here.** The payment ID hashes the signature together with everything else (`QDEV_TXID ‖ network ‖ whole payment`), and the block root uses that ID. Without the signature, a node can't check the remaining fields against the header.
- **Proposal.** Commit to two hashes: one for the fields that move coins, one for the key and signature. Either can then be dropped and the other still checked. This changes every payment and block ID, so it belongs in the new genesis that the open decisions need anyway.
- **Private payments** need this most. Their proofs are about 18 times larger than a signed payment.
- **Always keep** all headers, unspent coins, names, payout records, the reward window and enough recent full blocks to survive a reorganization. 2,016 blocks (7 days) would be about 15 MB with a payment in each.

## 3. Compact block relay

A node usually has a payment before the block that carries it. [BIP 152](https://github.com/bitcoin/bips/blob/master/bip-0152.mediawiki) sends the header and 6-byte short IDs, and [turns an average 1 MB block into about 9 KB](https://bitcoincore.org/en/2016/06/07/compact-blocks-faq/).

- Here a block with one payment would shrink from 7,509 bytes to about 190. FrostQore allows only one payment a block today, so the saving is small in total. It matters once blocks carry many.
- Short IDs must be keyed per connection, or an attacker can prepare two payments with the same one. The full block is still checked after it is put back together.
- It saves bandwidth, not disk.

## 4. Archival nodes (DatQoin)

- **At least some nodes must keep everything.** If all prune, nobody can verify from the first block. Each pruned node keeping a random share, as in Monero, spreads that load.
- **Containers fit the job.** An archive can store block containers without audio and sign them. The signature names who archived it. It never replaces checking the chain.
- **Test the copies.** Regularly ask an archive for random old blocks and compare them with the headers. A promise to store is worth little without that.
- Erasure coding would lower the cost of extra copies, but at under 1 GB a year plain copies are simpler. Look again if private payments arrive.

## 5. Authenticated snapshots

A new node replays every block today. A snapshot of the coins would let it start in minutes, but it has to know the snapshot is right.

| Way | Who is trusted | Change needed |
|---|---|---|
| Hash in the release, full check in the background, as in [Bitcoin's assumeutxo](https://github.com/bitcoin/bitcoin/blob/master/doc/design/assumeutxo.md) | Whoever reviews the release, until the check ends | None to consensus |
| State root in every block header | The proof of work | New block format |
| Accumulator, as in [Utreexo](https://eprint.iacr.org/2019/611): nodes keep a few hashes and payments carry proofs | The proof of work | New format; about 25% more download in Bitcoin's simulation |

- **Block headers carry no state root**, so today a snapshot can't be checked against the chain. A signature on one only shows who made it.
- A coin takes about 80 bytes, so a million unspent coins are 80 MB. That is small enough that an accumulator isn't worth its cost yet.
- A state root has to cover everything the next block depends on: coins, names, the 12-block reward window, held funds, payout approvals and difficulty data. Leaving one out would let two nodes agree on the root and still split.

## Suggested order

1. Now, no rule change: keep audio out of nodes, sync and archives.
2. **With the new genesis:** split the payment ID from its signature, and add a state root to the header. Both are Jacob's decision.
3. After that: pruning with a random kept share, then snapshots with a background check.
4. When blocks carry many payments: compact relay.

Before any of it carries value, it needs the reorganization, restart and hostile-peer tests in [MAINNET-ACCEPTANCE](https://github.com/FrosTether/frost-qore/pull/28), and an outside review.
