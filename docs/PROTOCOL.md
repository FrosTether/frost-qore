# Implementation boundaries

> Historical reference: historical QDEV/QTST implementation, not current mainnet monetary authority. See the [canonical activation path](../README.md).

## Exact schedule

The source table takes the integer floor after each multiplication by 758379/1000000. A table lookup by height is constant time. At nominal spacing, 596,364 blocks take 178,909,200 seconds, or 2,070 days and 17 hours. Actual epoch transitions are entirely height-based. Months, leap years and clock changes never modify rewards.

The initial subsidy is 1,337,082,420 atoms (13.37082420 QOIN). The maximum supply remains 3,300,000,008,241,991 atoms (33,000,000.08241991 QOIN). This permits 35 complete epochs, then 561,692 payments of 83,592 atoms. Height 21,434,432 pays the final 20,875 atoms. Higher heights have zero subsidy. The workspace tests sum all payments through the terminal height. Supply and phase rules make this network incompatible with earlier test chains.

On QDEV the parent of height zero is a fresh 32-byte network identifier with no output or state. Height zero must be mined, earns the ordinary subsidy and matures at height 60. No owner allocation occurs. The node requires the entire subsidy plus fees in the coinbase, a stricter development policy than the owner's ceiling helper. Fees are transfers. The accelerated development harness uses disposable data. Public genesis funding and launch parameters are unresolved.

## Deliberately isolated choices

QDEV and private QTST are admitted. See QTST.md for QTST rules. Mainnet is disabled. No legacy chain, addresses, keys, wallet imports, seeds or funds were used. Graysons Vault chain b8b1ec3fefb96834 remains external and untouched. No archive of a legacy repository is included.

* For QDEV, the 104-byte Tape A header and domain-separated block ID follow the supplied code. Header numbers are LE. Structural parsing checks lengths, magic, version, supported suite ID and nonzero compact field. Chain validation additionally demands suite 0x0104 (ML-DSA-87), exact target, parent, height, Merkle root, a nondecreasing timestamp, at most 120 seconds into the future at admission and a valid proof.
* The only QDEV compact encoding is u64 0x207fffff, representing 0x7fffff followed by 29 zero bytes. All other encodings fail. Hashes compare as unsigned big-endian byte arrays. Work is floor(2^256/(target+1)) = 2 per block. Most cumulative work wins, with lexicographically lower tip ID for a tie. The corresponding branch state is selected atomically in memory. QDEV difficulty remains fixed. Public 300 s ASERT remains blocked.
* RandomX 2.0.1 was taken from https://codeload.github.com/tevador/RandomX/tar.gz/refs/tags/v2.0.1 with SHA-256 cfa62704ab3c2fe85128a9987055edac44d02c7fd284673dec45f4f1fac7935d. See vendor/RandomX-2.0.1/LICENSE (BSD-3-Clause). The native binding sets RANDOMX_FLAG_V2. Seed = SHA3-256(domain || ASCII SEED || net || LE64(height/2048)). Domain is WAVENOTE_QOIN_RX2_V1. Input is domain || serialized header. Increment the LE64 nonce without wrap. Each process retains a single seed cache, dropping it before rotation. Light mode is the default, about 256 MiB per cache plus VM and process memory. QOIN_FULL=1 opts the CLI miner into a multi-gigabyte dataset. Do not use it on a 4 GB desktop. Nodes use light mode. QOIN_REST_MS adds a CLI rest per attempt. The desktop uses one light worker and an optional sensor cutoff. No fan control.
* Every QDEV block stores the header, 32-byte miner lock, LE64 payout and zero or one 5,343-byte spend. A spend contains suite BE16, input ID, recipient lock, amount and fee as LE64, public key (1,952 bytes), signature (3,309 bytes). Lock = SHA3-256(QOIN_LOCK_V2 || suite BE16 || public key). ML-DSA-65 signs SHA3-256(QDEV_TX_V2 || net || unsigned spend) with context WAVENOTE_SPEND_V2. An output may only be spent once. Sender change is implicit. A payment ID hashes QDEV_TXID || net || full spend with SHA3-256. That ID names the recipient output. Change hashes QDEV_CHANGE || payment ID. See Block::coinbase and Block::root for the one- or two-leaf Merkle tree.
* Signatures authorize spending. Addresses, keys disclosed at spend, amounts, timing, fees, inputs and outputs are public. No anonymity, shielded pool, Graysend, quantum privacy claim or legacy ECC authorization. Private key files use an 8-byte authenticated type, random 16-byte salt, 24-byte nonce, Argon2id v19 (64 MiB, 3 passes, 1 lane), XChaCha20-Poly1305, 4,032-byte key and 16-byte tag. Zeroizing guards cover the main Rust secret buffers. Temporary copies, GUI memory, swap, crash records and Python password pipes have no guaranteed erasure.
* Blocks are kept in one redb database, `chain.redb`, in a folder per network. Each node independently verifies every stored branch once; see [long chains](#long-chains). A sibling branch can replace the tip. The database locks itself, so a second process on the same folder is refused. The number of blocks is not limited. Local TCP frames start with the network magic and BE32 length, maximum 65,536 bytes. QTST, QOIN-RC and charter nodes reach other machines only through [sealed peers](#sealed-peers). Sybil resistance, autonomous discovery and distributed archive propagation are open.
* The QDEV post-settlement waveform derives from the block ID. QTST v4 uses the pre-solution wave seed described in QTST.md. The first previous ID is zero. PCM uses integer wrapping phases, linear interpolation of the 1,025-point LUT and 960-frame chunks. The frozen data is the rounded quarter sine scaled to 32,767, serialized LE16. There is no runtime sine or float consensus. A track has 14,400,000 stereo frames and a canonical 44-byte header. The UI plots a short window at the current track position and a path derived from block ID bytes. It is not a second settlement graph.

## Long chains

A node used to stop at 512 blocks, about 43 hours. It no longer has a limit. These are node choices, not block rules:

* **Memory.** The ledger is shared between states, so each block adds only its changes. The states of the newest 1,024 blocks a node added (about three and a half days) stay in memory; older ones are dropped.
* **Disk.** Block bytes stay in `chain.redb` and are read when needed. A block is written in one transaction before the node reports it, so a power cut leaves either the whole block or none of it. Block files from earlier versions are imported once and left where they are.
* **Restart.** The database keeps a hash of each block that passed every check, with the name of the rules it passed. On restart those blocks go through the ledger rules again, but not the proof of work or the tape. Under different rules every block is verified in full. A damaged block stops the node with an error.
* **Trust.** Anyone who can write to the data folder can also write those notes. To move a chain between machines, sync it, or export plain blocks with `qoin-node --export STORE OUT`. Don't copy someone else's database.
* **Syncing.** A node finds where its chain and a peer's part with a few requests, then fetches from there.
* **Deep branches.** A block that leaves the chain before the oldest state in memory is refused from strangers, because working out an old state is slow. A peer named in `QOIN_PEERS` may send one, so a new node that first saw a worthless chain can still move to the right one.
* **`coins` replies** list at most 600 outputs: unlocked first, then largest. `balance` always counts all of them.

Still open for a chain that runs for years: a faster start (every start replays the ledger rules for the whole chain) and a limit on worthless side blocks.

## Sealed peers

QTST, QOIN-RC and charter nodes talk to other machines over fOTR: ML-KEM-1024 with X25519, and XChaCha20 with a MAC on every record. Both ends prove a key they were given in advance.

| Setting | Meaning |
|---|---|
| `QOIN_SEALED_ADDR` | Where to accept sealed peers, for example `0.0.0.0:19190`. Off when unset. |
| `QOIN_PEER_KEYS` | The keys allowed to connect, separated by commas. Anyone else is refused. |
| `QOIN_PEERS` | Peers to sync with, as `fotr://HOST:PORT#KEY`. A plain address is refused on these networks. |
| `QOIN_NODE_KEY` | This node's private key file. Made on first use, readable only by its owner. |

The listener limits connections and requests per address. The plain port stays on the loopback address. The transport has had no outside security review.
