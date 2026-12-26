# FrozenOpus rehearsal

A separate, zero-value network that tries four ideas together: keys that change with every payment, node links made of Opus packets, FroZen encryption throughout, and AI prompts that leave the device without the asker's details. Code: `apps/frozen-opus`. Network name: `OPUS-REHEARSAL`. Nothing here touches QOIN, and nothing here has had an outside review. Don't use it for real money or real secrets.

## What it does and doesn't do

| Idea | Here | State |
|---|---|---|
| Rotating keys instead of one private key | Every lock's key signs once and is destroyed (LM-OTS, RFC 8554) | Established signature; the rolling-lock rules are new |
| Quantum safety | Signatures rest on SHA-256; key exchange is X25519 + ML-KEM-768; offers and receipts use ML-DSA-87 | Established parts, new combination |
| FroZen encryption | Same FZPK1, FZKX1 and FZ1 formats as `frozen_ai/seal.py`, checked against its output | Your format; no outside review |
| Opus as the network | Nodes talk only in Opus-over-RTP packets with sealed data in the padding | Works; still runs on ordinary UDP/IP |
| AI on nodes | Any node can offer a model; jobs are sealed and relayed | Works; nothing proves which model ran |
| Hiding identity in prompts | Replaced on the asker's device, restored in the answer | Lowers risk; not anonymity |
| Wownero-style hidden senders and amounts | **Not here.** Amounts and the lock-to-lock trail are public | See "Privacy on the chain" |

## Keys and coins

A *lock* is `SHA3-256("FROZEN-OPUS/LOCK/1" ‖ type ‖ I ‖ K)` for one LM-OTS key (`LMOTS_SHA256_N32_W8`). It holds a balance.

The first signature from a lock empties it. The payments go out and the rest **rolls** to `next`, a new lock the owner names. The old lock is retired for good. Anything sent to a retired lock later follows the same path to its owner's live lock, so paying an old address still works. A one-time key therefore never needs to sign twice, even if payments cross.

The wallet derives each key from a chain secret and then replaces that secret with its hash, so spent keys can't be rebuilt from the file. Signing destroys the key and saves the file before the payment is released.

Some secret always has to exist, or nobody could prove which coins are theirs. Here it is the chain secret, and the backup code is a copy of it. `wallet heal` mixes in new randomness and moves the coins, so older copies can't derive the new keys. It also gives a new backup code, and the old one stops covering those coins. Never run two copies of a wallet at once: they could sign with the same key.

A payment with one input and one recipient is 1,260 bytes. The same on QOIN with ML-DSA-87 is 7,333.

## Chain

RandomX v2 through `qoin-pow` with its own seeds, 300-second ASERT, heaviest chain wins. The reward is `(cap − issued) >> 20`, CryptoNote's smooth emission with this repository's 33,000,000.08241991 cap, so it starts near 31.47. No premine. Block rewards mature after 10 blocks. The cap, emission and timing are placeholders for you to decide.

## Links

Each link sends one 1,200-byte RTP packet every 20 ms in each direction, busy or not. A watcher can see that two addresses are connected, but not when a payment, block or prompt passes. The packet holds a real 24 kbit/s Opus frame, a quiet tone picked by the newest block, and an experimental extension (ID 120, [draft-ietf-mlcodec-opus-extension](https://datatracker.ietf.org/doc/draft-ietf-mlcodec-opus-extension/)) in the padding that carries the sealed data. Ordinary decoders play the tone and skip the rest.

* The caller pins the node's key: `IP:PORT#PIN`. The handshake is one FroZen pairing to that key and one to a fresh caller key. The caller stays anonymous.
* The AES-256-GCM key changes every 64 packets (1.28 s) through a one-way chain. Links are rebuilt every hour.
* A server answers strangers with one same-size packet each and keeps no state until they prove their address.
* Cost: about 490 kbit/s each way per link, or 5.3 GB a day each way. Up to about 54 kB/s of data fits.

The data rides **beside** the sound. A phone network or call app that re-encodes audio would delete it. Data inside the sound itself survives that, but only at tens of bytes a second, which is what Frozen AI's tones are for. These links also aren't built to fool a censor: they have no call setup and no encryption header a real call would show.

## Private AI prompts

1. The asker's device replaces details from the wallet's private list and from patterns (emails, phones, cards, "my name is ..."). A model on the same device can look for more (`--local-ai`). Stand-ins are new for every prompt.
2. The prompt is sealed to one AI node and handed to a relay. The relay sees who asks but not what. The AI node sees the scrubbed prompt but not the asker's address.
3. The answer comes back sealed and signed with ML-DSA-87, and the device puts the real details back.

Limits:

* Unlisted names without a cue are missed, and so are rare facts and writing style. In [one study](https://arxiv.org/abs/2609.33903), 50 to 75% of coding-chat users were matched to at least one conversation from content alone, with names out of the picture.
* If the relay and AI node work together, they can link the asker to the prompt.
* A paid job shows the AI node which lock paid. Free offers don't have that trail.
* The receipt proves which node answered, not that it ran the model it claims.
* An unmined payment can still be undone by a competing block. For real value, wait for blocks.

AI work never mints coins or decides blocks, because nobody can cheaply check that it was done.

## Privacy on the chain

Wownero hides the sender with CLSAG rings, the amount with Bulletproofs+, and the receiver with one-time addresses. All three rest on elliptic curves, which a large quantum computer breaks. Of these, only one-time addresses are carried over: give each payer a fresh lock over a private channel.

The nearest quantum-safe replacements are research: lattice proofs such as [SMILE](https://eprint.iacr.org/2021/564) (about 30 KB for two inputs and two outputs) or hash-based STARKs ([PRIVACY.md](PRIVACY.md) estimates 50 to 150 KB). One-time locks fit the STARK route well, because a spend would prove "I know the key of one unspent lock" using hashes alone.

## Try it

```sh
cargo build --locked --release -p frozen-opus
X=target/release/frozen-opus
$X wallet new me.fz && $X wallet address me.fz      # prints a LOCK
$X node --data relay --listen 127.0.0.1:47201       # prints its ADDR
$X node --data ai --listen 127.0.0.1:47202 --peer ADDR --mine LOCK \
   --ai http://127.0.0.1:11434 --model qwen2.5:1.5b --payout LOCK2
$X wallet private me.fz "Your Name" "Your Street"
$X ask me.fz "Write a letter. My name is Your Name." --node ADDR
```

`--ai` takes any OpenAI-compatible server on the same machine, such as Ollama, or `echo` for a test. `ask --dry-run` shows what would be sent without sending it. A mining node uses about 550 MB of memory, others about 270 MB.

Tests: `cargo test --locked --release -p frozen-opus`. They cover the RFC 8554 vector, boxes made by Frozen AI, links that lose and reorder packets, reorganizations, and a paid prompt across four nodes with real RandomX.

## Not here yet

Peer discovery (peers are listed by hand), limits on what one caller may ask for, block pruning, hidden amounts and senders, refunds from AI nodes, and an outside review of all of it.
