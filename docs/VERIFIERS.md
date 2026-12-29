# Icelinker (verifier) rewards on OM-REHEARSAL

20% of each block goes to icelinkers: nodes that rebuild a block's five-minute sine and prove it. 65% goes to mining shares, and 15% is held for AI training and audits ([FAIR-LAUNCH.md](FAIR-LAUNCH.md)). Leaving a node switched on earns nothing.

## The proof

An icelinker rebuilds the canonical Tape B waveform of the tip's wave seed and binds it to a RandomX proof at share difficulty:

```
challenge.tx_merkle_root = SHA3-256("QOIN/VERIFY/1" ‖ network ‖ owner ‖ pcm_digest(parent wave seed))
```

The other header fields match a share challenge (REHEARSAL_MAGIC, height, parent, target, nonce). A block carries up to 32 proofs, sorted by owner then nonce, as a count byte and 40-byte entries, committed in the coinbase root under `QOIN/VERIFIED/1`. Every node checks each proof against its own copy of the sine.

## Which block pays

A block's contents are fixed before its five minutes start. So the shares and proofs found **during** block N's round are carried by block N+1, for listeners and icelinkers alike. Block 0 can carry neither. Block 1 can carry shares but no icelinker proofs, because there was no sine to check during block 0.

## The split

The 20% is split in proportion to proofs found over the last 12 blocks, like the miners' 65%.

- One address with ten proofs earns what ten addresses with one proof each earn. Extra identities gain nothing.
- A miner who leaves icelinkers out does not get their 20%. It still goes to the icelinkers of the last 12 blocks. The miner gets it only when none of those blocks has a proof.
- When more proofs arrive than fit, a node keeps the 32 lowest draws instead of the first 32 to arrive, so a faster connection does not help. This is node policy, not a consensus rule.

Nodes that follow each other also copy each other's waiting shares and proofs (`pool`), so people connected to either node get paid.

## Commands

`verify-job` returns `PARENT HEIGHT BITS SINE`; `verify PARENT OWNER NONCE` checks and queues a proof. `frostweaver HOST:PORT ADDRESS --icelink` keeps going; `--verify` does it once.

## Notarizing something else

`frostweaver PORT HASH --icelink` works with any 32-byte hash as the address. The proofs are normal ones, so the block that carries one commits to that hash: whatever it describes existed before that block. No key matches the hash, so the test coins they earn are burned. A block keeps the 32 best proofs, so leave it running until one gets in. The [Frozen AI test token](https://github.com/FrosTether/frozen-ai/blob/main/docs/token.md) uses this to notarize its ledger; the chain itself has no rule for that token.

## Known limits

- A cheat could copy the sine digest from another node instead of rebuilding it. The RandomX work still has to be done.
- Whoever makes a block chooses which waiting proofs go in it. The 12-block window limits what leaving someone out gains, but does not remove it.
- This changes the OM-REHEARSAL rules and its network id. Start nodes with fresh data.
