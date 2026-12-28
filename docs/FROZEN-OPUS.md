# FrozenOpus rehearsal

A separate, zero-value network that tries several ideas together: keys that change with every payment, mining rounds built on a solfeggio tape, optional private payments that a quantum computer shouldn't open, node links made of Opus packets, FroZen encryption throughout, and AI prompts that leave the device without the asker's details. Code: `apps/frozen-opus`. Network name: `OPUS-REHEARSAL`. Nothing here touches QOIN, and nothing here has had an outside review. Don't use it for real money or real secrets.

## What it does and doesn't do

| Idea | Here | State |
|---|---|---|
| Rotating keys instead of one private key | Every lock's key signs once and is destroyed (LM-OTS, RFC 8554) | Established signature; the rolling-lock rules are new |
| Quantum safety | Signatures rest on SHA-256; key exchange is X25519 + ML-KEM-768; blocks, offers and receipts use ML-DSA-87; private payments use STARKs | Established parts, new combination |
| FroZen encryption | Same FZPK1, FZKX1 and FZ1 formats as `frozen_ai/seal.py`, checked against its output | Your format; no outside review |
| Opus as the network | Nodes talk only in Opus-over-RTP packets with sealed data in the padding | Works; still runs on ordinary UDP/IP |
| AI on nodes | Any node can offer a model; jobs are sealed and relayed | Works; nothing proves which model ran |
| A tape for every mining round | One of nine tones on the left, the miner's beat on the right; each attempt uses a second of side A and one of side B | Works; the sound is public and secures nothing |
| 80/20 rewards | 80% to miners, 20% to Icelinkers, who play the last tape again | The split OM-REHEARSAL used before it added held parts; AI nodes are Icelinkers by default |
| Forward-secret AI prompts | Every prompt has its own key, destroyed after use | Works; established parts, our protocol |
| A model sized to the device | Times the memory, then the real model | Works; the speed a node offers is its own claim |
| Hiding identity in prompts | Replaced on the asker's device, restored in the answer | Lowers risk; not anonymity |
| Private payments, if you choose them | A STARK proves you hold an unspent note without saying which | Works; our circuit is new and unreviewed |
| Public miners and AI nodes | Each signs with one lasting ML-DSA-87 identity | A public key, not a checked legal name |
| A sound for every payment and block | A tune that holds the whole hash | Shows the hash; doesn't secure it |

## Keys and coins

A *lock* is `SHA3-256("FROZEN-OPUS/LOCK/1" ‖ type ‖ I ‖ K)` for one LM-OTS key (`LMOTS_SHA256_N32_W8`). It holds a balance.

The first signature from a lock empties it. The payments go out and the rest **rolls** to `next`, a new lock the owner names. The old lock is retired for good. Anything sent to a retired lock later follows the same path to its owner's live lock, so paying an old address still works. A one-time key therefore never needs to sign twice, even if payments cross.

The wallet derives each key from a chain secret and then replaces that secret with its hash, so spent keys can't be rebuilt from the file. Signing destroys the key and saves the file before the payment is released.

Some secret always has to exist, or nobody could prove which coins are theirs. Here it is the chain secret, and the backup code is a copy of it. `wallet heal` mixes in new randomness and moves the coins, so older copies can't derive the new keys. It also gives a new backup code, and the old one stops covering those coins. Never run two copies of a wallet at once: they could sign with the same key.

A payment with one input and one recipient is 1,260 bytes. The same on QOIN with ML-DSA-87 is 7,333.

## Chain

RandomX v2 (Wownero's family of proof of work) through `qoin-pow` with its own seeds, 300-second ASERT, heaviest chain wins. Coins per block match mQoin, the Wownero-like coin in `frost-wownero`, in `apps/frozen-opus/src/coins.rs`: 31.33703149 to start, a little less every block, half after about 596,088 blocks (5 years 8 months), then a tail of 0.61803398 until the 33,000,000.08241991 cap. No premine. mQoin's own proposal starts at 31.33700000 and leaves the cap open; this version settles both. OM-REHEARSAL itself has moved to the QOIN schedule. Block rewards mature after 10 blocks.

### The tape

Every round has a five-minute Tape B (see [FROSTNOTE.md](FROSTNOTE.md)):

* The parent block picks one of nine solfeggio tones. Every miner in the round has the same one, on the left.
* The miner's lock and identity set the right side: the same tone plus a beat of 4, then 7.83, then 10.10 or 11.11 Hz. Heard on headphones, the beat is the difference between the round's tone and this miner's.
* The tone runs until second 296. **Side A** is seconds 4 to 150, **side B** is 150 to 296.
* Each mining attempt picks one second from each side by its own hash. Their SHA3 digests join the header before RandomX, so an attempt needs both sides and another miner's tape doesn't work.

This isn't IOTA's design. IOTA links each transaction to earlier ones and has no single chain. Here two sides join in one block and the chain stays a line. Late blocks do still count: a losing block is paid as a share.

The tape is made from public data, so anyone can play it ahead of time. It doesn't prove that 296 seconds passed; difficulty keeps the pace. `frozen-opus tape FILE.wav` saves the newest one.

### 80% and 20%

Both parts are paid by work over the last 12 blocks, with the code [OM-REHEARSAL](FAIR-LAUNCH.md) uses for its miner and node parts.

* **80% to miners.** An attempt worth a quarter of a block is a *share*. The next block carries up to 8 of them, so small miners are paid between blocks.
* **20% to Icelinkers.** They play the newest block's tape again and prove it with a quarter block of work. A block carries up to 8 of these *checks*. If the last 12 blocks have none, the block's finder gets the 20%.

An AI node is an Icelinker unless told not to be (`--icelink off`), and it stops checking while it has a prompt to answer. A node that mines and checks tries 80% to mine and 20% to check.

The 20% pays for checking, **not for AI work**. Nobody can cheaply tell a real answer from a fake one, so paying new coins for answers would pay whoever fakes the most. A node without a model can earn the 20% too. And as on OM-REHEARSAL, a check proves the tape was played, not that the node verified the whole chain; whoever finds a block chooses which waiting proofs go in.

Every block names its miner's public identity and carries that identity's ML-DSA-87 signature, about 7 KB. Rewards always go to a public lock. Identities are keys, so one miner can hold several, and nothing ties a key to a person unless they publish it. `frozen-opus miners` lists who mined what.

Timing and maturity are placeholders for you to decide.

## Links

Each link sends one 1,200-byte RTP packet every 20 ms in each direction, busy or not. A watcher can see that two addresses are connected, but not when a payment, block or prompt passes. The packet holds a real 24 kbit/s Opus frame with the newest block's tune, and an experimental extension (ID 120, [draft-ietf-mlcodec-opus-extension](https://datatracker.ietf.org/doc/draft-ietf-mlcodec-opus-extension/)) in the padding that carries the sealed data. Ordinary decoders play the tune and skip the rest.

* The caller pins the node's key: `IP:PORT#PIN`. The handshake is one FroZen pairing to that key and one to a fresh caller key. The caller stays anonymous.
* The AES-256-GCM key changes every 64 packets (1.28 s) through a one-way chain. Links are rebuilt every hour.
* A server answers strangers with one same-size packet each and keeps no state until they prove their address.
* Cost: about 490 kbit/s each way per link, or 5.3 GB a day each way. Up to about 54 kB/s of data fits.

The data rides **beside** the sound. A phone network or call app that re-encodes audio would delete it. Data inside the sound itself survives that, but only at tens of bytes a second, which is what Frozen AI's tones are for. These links also aren't built to fool a censor: they have no call setup and no encryption header a real call would show.

## Sounds

Every payment and block has its own 3.84-second tune: 32 beats, one for each byte of its hash, with a low and a high note for the two halves of the byte. No two hashes share a tune. `sound ID FILE.wav` writes it, `sound ID FILE.svg` draws it, and `sound check` reads the hash back from the recording. The tune on a link also survives Opus, so a listener can read the newest block's hash from the audio.

The hash secures the coin, not the tune. Anyone can play any tune, so a sound alone never proves a payment. A wallet has to find that hash on the chain.

## Private AI prompts

1. The asker's device replaces details from the wallet's private list and from patterns (emails, phones, cards, "my name is ..."). A model on the same device can look for more (`--local-ai`). Stand-ins are new for every prompt.
2. The AI node makes a key for this prompt alone and signs it. The prompt is sealed to that key and handed to a relay. The relay sees who asks but not what. The AI node sees the scrubbed prompt but not the asker's address.
3. The answer comes back sealed and signed with ML-DSA-87, and the device puts the real details back.
4. The node's next Icelinker check carries the receipt, so the chain shows it. `frozen-opus receipt ID` looks it up.

**Forward secrecy.** The key is X25519 plus ML-KEM-768. The AI node destroys its half when the job opens, or after two minutes if none comes, and the asker's half never leaves memory. Someone who records every packet and later steals every lasting key still can't open the prompt. It doesn't help against a node that is broken into while it answers, or one that keeps what it reads.

**What the chain learns.** One hash. It is salted with the job's own key, so nobody else can test a guess at the prompt or answer against it. It shows that a node answered something around then. The chain is quantum-*resistant*: it runs on ordinary computers. Each check carries one receipt, so a busy node's receipts queue up, and up to 1,000 wait in memory.

Limits:

* Unlisted names without a cue are missed, and so are rare facts and writing style. In [one study](https://arxiv.org/abs/2609.33903), 50 to 75% of coding-chat users were matched to at least one conversation from content alone, with names out of the picture.
* If the relay and AI node work together, they can link the asker to the prompt.
* A paid job shows the AI node which lock paid, unless you pay with `ask --private`. Free offers have no trail either.
* The receipt proves which node answered, not that it ran the model it claims.
* An unmined payment can still be undone by a competing block. For real value, wait for blocks.

AI work itself never mints coins or decides blocks, because nobody can cheaply check that it was done.

## Which model fits the device

`frozen-opus speed` uses the tiers from Frozen AI's `tiers.py`. That picks by memory size alone; this also looks at speed.

1. It reads memory flat out for a second. To write one token a model reads all its active weights, so memory speed divided by that size is the most a device can reach. Real speed is often well below it, so a model is picked only if its limit is at least 10 tokens a second.
2. With a local AI server (`--ai URL`), it times a real answer from each Frozen AI model the server has, best first, and takes the first that writes 5 tokens a second.

`node --ai URL --model auto` does the second step at the start. The measured speed goes into the node's signed offer, so askers can compare. It is the node's own claim. Memory size is read on Linux and Android only.

## Trainers

There are no trainers here yet. Nodes only answer prompts. Frozen AI's [token design](https://github.com/FrosTether/frozen-ai/blob/main/docs/token.md) already has one: people encrypt an example to a trainer, who reads it, accepts it and pays for it. Bringing that here would add:

* **A public identity for each trainer**, the same kind miners and AI nodes have.
* **A signed record for every training run**: base model, a hash of the accepted examples, settings, and a hash of the result. AI nodes could then say which run their model came from.
* **Payment from the trainer's own coins**, public or private for the contributor. Training would mint nothing, for the same reason AI work doesn't.

Three limits would remain. The trainer reads the examples it accepts, so they are private from everyone else but not from the trainer. Withdrawing an example doesn't un-train a model. And a record shows what a trainer claims, not that the training was done as claimed.

## Private payments

Payments are public unless you choose otherwise. The option is a pool:

1. `wallet hide` moves coins from a public lock into *notes* with fixed values: 1, 2 or 5 times a power of ten, from 0.1 to 1,000 coins.
2. `wallet private-address` makes a one-time address, which is a list of commitments. `wallet send-private` pays it, or pays a public lock.
3. Each spend shows a *nullifier*, a number only that note can produce, and a proof that says: "a note with this value and this nullifier is in the pool". Nobody learns which note. A second spend would show the same nullifier, so it is refused.

| Everyone sees | Nobody else sees |
|---|---|
| Deposits, and which lock made them | Which note is being spent |
| The value of each note going in and out | Who holds a note |
| When each payment happens | Which outputs are the change |

**How private it is depends on use.** With few notes in the pool, or a deposit followed at once by a spend of the same value, a guess is easy. A payment to a public lock shows the amount. The sender knows the note they made for you, but can't see when you spend it. Wallets download the whole pool, so a node can't tell which notes they hold, but the node you submit through sees your address and the payment together.

**The proof** is a STARK made with [Plonky3](https://github.com/Plonky3/Plonky3) 0.8.0: 128 rows of Poseidon2 over KoalaBear, a tree 24 levels deep (16.7 million notes), and Keccak for the proof's own commitments. A proof is about 134 KB, takes 0.2 seconds to make and 0.014 to check. The fee is about 0.015 coins a note, and the wallet adds whatever is too small for a note, so it usually comes to 0.1. A transaction can spend up to three notes.

**What it rests on:**

* Hash functions only, no elliptic curves or lattices, so Shor's algorithm has nothing to attack. Plonky3's calculator gives 128 bits with its proven list-decoding bounds, treating the hash as ideal. That is a figure for ordinary computers. Grover's algorithm lowers it, and we have no exact quantum figure.
* Poseidon2 is much younger than SHA-3 and under active attack by researchers. In 2026 a [full-round collision](https://eprint.iacr.org/2026/1760) was claimed for a related hash, Poseidon, when an attacker picks part of its design. That isn't this hash or these constants, but it is a reason to be careful.
* The circuit is ours and nobody outside has reviewed it. A mistake could let someone take coins that others put in the pool. It couldn't make new coins: the chain counts what is in the pool and never pays out more.

Wownero's rings, hidden amounts and one-time addresses all rest on elliptic curves, which a large quantum computer breaks, so none of that code is used. The price is fixed note values, larger payments and, until many people use the pool, a smaller crowd to hide in.

## Try it

```sh
cargo build --locked --release -p frozen-opus
X=target/release/frozen-opus
$X speed                                            # what can this device run?
$X wallet new me.fz && $X wallet address me.fz      # prints a LOCK
$X node --data relay --listen 127.0.0.1:47201       # prints its ADDR
$X node --data ai --listen 127.0.0.1:47202 --peer ADDR --mine LOCK \
   --ai http://127.0.0.1:11434 --model auto --payout LOCK2
$X wallet private me.fz "Your Name" "Your Street"
$X ask me.fz "Write a letter. My name is Your Name." --node ADDR
$X wallet hide me.fz 20 --node ADDR                 # optional: go private
$X ask me.fz "Same again." --node ADDR --private
$X sound PAYMENT payment.wav                        # hear a payment
$X tape round.wav --node ADDR                       # hear the newest round (58 MB)
$X receipt RECEIPT --node ADDR                      # is an answer on the chain?
```

`--ai` takes any OpenAI-compatible server on the same machine, such as Ollama, with `--model auto` for a Frozen AI model or any model by name, or `echo` for a test. `ask --dry-run` shows what would be sent without sending it. A node that mines or checks uses about 550 MB of memory, others about 270 MB, on top of the model.

Tests: `cargo test --locked --release -p frozen-opus`. They cover the RFC 8554 vector, boxes made by Frozen AI, links that lose and reorder packets, reorganizations, and paid prompts, public and private, across four nodes with real RandomX. For the private pool they try forged, redirected, repeated and damaged spends, and change every cell in the circuit's key rows to check that a rule breaks.

## Not here yet

Peer discovery (peers are listed by hand), limits on what one caller may ask for, block pruning, trainers, moving private coins with `wallet heal` (send them to a public lock first), refunds from AI nodes, and an outside review of all of it.
