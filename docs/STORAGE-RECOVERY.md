# QOIN-RC and rehearsal block-store recovery

The node still keeps its bounded, 512-entry in-memory state map. This is an
incremental improvement to its on-disk block files, not scalable production
storage, an activated genesis, or an authenticated remote-peer rollout.

## Audit a stopped store or an immutable copy

Use `qoin-node --audit-store BLOCK_DIR NETWORK`, where `BLOCK_DIR` is the
existing **network-specific** directory which directly contains the
`000000-<block-id>.blk` files. For example, with a disposable QOIN-RC copy:

```sh
qoin-node --audit-store /path/to/copy/QOIN-RC/<network-id> QOIN-RC
```

The auditor starts from empty state for the selected network; it never
creates a missing directory, opens a listener, injects the disposable
genesis, records a local clock receipt or changes files. It revalidates
each canonical block against its parent and selects the chain by the same
chainwork and block-ID tie-break rule as normal startup. An empty store
reports zero records: that is not evidence of activation. Use a stopped
store or immutable copy; this is not a filesystem snapshot of a changing
live directory.

The reported status includes the network identifier, next height, tip,
issued amount, chainwork and number of stored entries (including forks).
A wrong network, missing parent, altered block, malformed name, truncated
or oversized file, nonregular record or a store exceeding the existing
limit fails closed. Do not automatically delete or truncate a damaged
committed file. Preserve it and restore from a separately verified backup.

## Durable publication and QTST receipts

Accepted block bytes are staged in the target directory; the file is
synced, linked under its final canonical name without replacement, and
the directory is synced before in-memory state advances. An exact existing
file is an idempotent retry. A conflicting final pathname is rejected and
left untouched. Stale staging files are ignored by replay; they do not
authorize any block. This relies on a local filesystem with durable file
and directory fsync and same-directory hard links. Use one node writer per
data directory.

Ordinary QTST startup reconstructs missing *local admission receipts*
conservatively from stored block header time and the parent's retained
admission floor. It does not rewrite existing receipts. Retain backups of
both block files and receipts when possible. The audit command intentionally
does not certify local elapsed-time receipts or claim that a historical
miner performed the live Part A/Part B timing procedure.

No changes were made to consensus, monetary parameters, the disposable
candidate genesis, network gates or transaction privacy. The activation
preflight remains blocking: independent durable/scalable state, authenticated
peer transport and full two-node/reorg/restart/matured payment evidence,
independent PQ security review, and explicit release/activation approvals
are still required.

The current pinned QOIN-RC fixture has header suite 0x0101, but the actual
consensus rule requires qoin_crypto::ML = 0x0104. The binary's full verifier
rejects it (header or Merkle mismatch); the preflight reports this separately
from the passing monetary audit. No fixture, network, suite or genesis was
changed.
