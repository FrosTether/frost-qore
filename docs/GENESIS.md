# Making the genesis WAV

> Historical reference: historical GENESIS-TEST procedure; never a mainnet charter. See the [canonical activation path](../README.md).

Status: works on private, zero-value test chains (`GENESIS-TEST`). This code can't start a chain with value.

The genesis is block 0. Its WAV is the five-minute tape every node rebuilds from that block, so the audio is public and holds no secret. Never derive a key from it.

## Setting the tone

Every ordinary block lands on one of nine carriers: `wave seed mod 9` picks 174, 285, 396, 417, 528, 639, 741, 852 or 963 Hz. That is unchanged.

Block 0 of a charter chain plays the tone its charter names instead: any of those nine and nothing else. 432 Hz is not one of them: a charter naming it is refused as a quaron tone. The first eight bytes of its wave seed are the name itself, such as `TONE0528`, and the other 24 come from the block as usual. Everything that renders or checks a tape reads the seed, so nothing else has to know. The block commits to that tape, so a genesis sealed over any other tone is refused.

## The charter

A small public text file, in exactly this form:

```
QOIN TEST GENESIS CHARTER 2
name=my-test
tone=528
not-before=1798761600
dedication=6214f1318d1aa0656cfbf519369f8a6f5331d223b605bbde3e44ad445d1c7e62
imprint=<64 hex characters, see below>
invite-threshold=2
invite-key=<address of an invite wallet>
invite-key=<address of a second one>
invite-key=<address of a third one>
```

Its hash is the network id, and block 0 names the network id as its parent. So the genesis, its WAV and every later signature commit to every byte of the charter. Changing one byte makes another chain. Everything else follows the [fair launch rules](FAIR-LAUNCH.md); OM-REHEARSAL is unchanged.

### Dedication and imprint

`dedication` is fixed: the commitment to the Love Always recording, for Uncle Larry and Jacob. It covers the decoded sound, never the FLAC file, so retagging the file changes nothing. The recording stays off the chain. Check a copy with `python3 scripts/check-dedication.py FILE.flac`, which decodes it as a stream.

`imprint` is required, and it holds one thing: a solfeggio tone you pick, or a bioscan.

```bash
bin/qoin-genesis imprint tone 528 my.opening
bin/qoin-genesis imprint bioscan my.opening < packed_morph_hex.txt   # packed_morph_hex from FrostGTA's face scan
bin/qoin-genesis check-imprint IMPRINT my.opening
```

Each prints a 32-byte commitment over fresh randomness. Nobody can tell from it which of the two you used. That also means no node can check it: the tool refuses to make an imprint with neither, but a modified tool could put any 32 bytes there. Keep the opening private. It holds a salted digest, not the scan; no photo or face measurement is written or sent.

### Payout keys

After the invite keys a charter may name exactly three payout keys, sorted, as `payout-key=<address>` lines. Two of them can pay out the coins held for [AI training and audits](FAIR-LAUNCH.md#the-held-15). With none, those coins are held for good. Say publicly who holds the keys. Anyone holding two of the three controls 15% of all new coins, so give them to three different people if no one should pay out alone.

```bash
bin/qoin-genesis charter charter.txt my-test 528 $(date +%s) IMPRINT 0 --payout KEY1 KEY2 KEY3
bin/qoinlocker approve-payout PORT WALLET training ADDRESS ATOMS approval.tx
bin/frostweaver PORT MINER 1 approval.tx     # one approval per block, within three blocks of signing
```

## A later invite-only fork

Anyone can fork any chain by changing the software. What can't be added afterwards is proof of who was entitled to invite people. That has to be in the genesis, so the charter names the invite keys now:

* **Keys.** Up to nine ML-DSA-87 addresses, and how many of them must sign. Two of three survives one lost or stolen key. Use wallets that hold no coins, kept in different places. With `invite-threshold=0` the chain records that nobody was given this power.
* **What they can do today.** Nothing. They get no coins and can't change blocks. They matter only if people choose to run the fork.
* **Fork id.** `SHA3-256("QOIN/FORK/INVITE/1" ‖ network ‖ height ‖ last open block)`. It differs from the parent chain's id, so a payment signed on one side can't be replayed on the other.

### The generator, and what lets someone in

`qoin-genesis invite` makes an invite that always sounds one of the nine tones. The tone is a label. All nine are public, and anyone can generate them, so a tone can't be the invitation. **The invitation is the signature** by enough of the genesis invite keys over the fork id, the member's address, a serial number and an expiry height. A correct tone without signatures is refused.

`crates/qoin-consensus/src/invite.rs` has the invite format, the generator, the signature check and the "everyone paid by this block is invited" check, with tests. **No block rule uses it yet.** Before a fork, these still need deciding and building: where the member list lives (a two-signature invite is 14,487 bytes and a block holds 10,240), how invites are withdrawn, whether people without an invite can still spend coins they had, and the height it starts.

Naming invite keys is a promise to everyone who joins the open chain. Say at launch that the keys exist, who holds them and what they could be used for.

## Try it

```bash
cargo build --release --locked
python3 scripts/test-genesis.py out 528     # everything below, with throwaway keys, about 21 minutes
```

By hand, with throwaway wallets:

```bash
bin=target/release
$bin/qoinlocker new miner.qme       # repeat for invite1.qme, invite2.qme, invite3.qme
$bin/qoin-genesis charter charter.txt my-test 528 $(date +%s) IMPRINT 2 INVITE1 INVITE2 INVITE3
export QOIN_CHARTER=$PWD/charter.txt
$bin/qoin-node data 35551 GENESIS-TEST &
QOIN_TONE=528 $bin/frostweaver 35551 MINER_ADDRESS 1       # five minutes; the miner's own tone, one of the nine
python3 scripts/genesis-wav.py 35551 charter.txt genesis.wav
```

`genesis-wav.py` works out the seed from the block and charter in Python, compares every sample and checks the block's commitment to the audio, so it doesn't rely on the Rust code being right.

A round can end without a proof. No genesis exists then; run it again.

## Before a real genesis

It can't be undone or edited, so all of this comes first. The [fair launch checklist](FAIR-LAUNCH.md#before-any-launch-with-value) still applies in full.

- [ ] The rules are final. Any later rule change is a fork.
- [ ] A separate network for the real chain, with its own magic and first line, its charter in the source and its block 0 pinned, so nodes accept only that genesis.
- [x] Nodes no longer stop at 512 blocks. See [long chains](PROTOCOL.md#long-chains).
- [ ] A node has run for weeks on a real server with a real chain. So far a 530-block chain has been tested, on one machine.
- [x] Encrypted node connections between named peers, with rate limits. See [sealed peers](PROTOCOL.md#sealed-peers).
- [ ] Peer discovery.
- [ ] Independent security review, a public test run of at least 7 days, launch time announced at least 14 days ahead, and legal advice.
- [ ] The wallet that gets the first block's reward has been restored from its backup once.
- [ ] The invite wallets have been made and backed up in different places, or the charter says there are none.
- [ ] The tone, name and start time are chosen.
