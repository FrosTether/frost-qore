# Verifier rewards (OM-REHEARSAL)

On the OM-REHEARSAL network a block's 20% bonus goes to its verifier nodes instead of the miner who sealed it. The 80% pool is unchanged: it splits across the block proofs and shares of the last 12 blocks.

A verifier rebuilds the parent block's five-minute sine (the canonical Tape B waveform of its wave seed) and binds it to a RandomX proof at share difficulty:

```
challenge.tx_merkle_root = SHA3-256("QOIN/VERIFY/1" ‖ network ‖ owner ‖ pcm_digest(parent wave seed))
```

The other header fields match a share challenge (REHEARSAL_MAGIC, height, parent, target, nonce). A block carries up to 16 attestations, one per owner, sorted by owner, serialized after the shares as a count byte and 40-byte entries, and committed in the coinbase root under `QOIN/VERIFIED/1`. Every node checks each attestation against its own copy of the parent's sine.

The 20% is split equally among the block's verifiers, one atom of remainder each in ascending lock order. A block with no verifiers pays the 20% to its miner, as before. There are no verifiers at height 0.

Node commands (public port): `verify-job` returns `PARENT HEIGHT BITS SINE`; `verify PARENT OWNER NONCE` checks and queues an attestation for the next template. `frostweaver HOST:PORT LOCK --verify` rebuilds the sine itself, compares it with the node's, finds a proof and submits it.

A verifier could copy the sine digest from another node instead of rebuilding it. The RandomX work is what keeps fake verifiers from being free.

This changes the OM-REHEARSAL block format. Start rehearsal nodes with fresh data.
