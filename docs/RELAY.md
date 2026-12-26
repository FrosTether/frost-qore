# Qore relay: messages for Frozen Messenger

`apps/qore-relay` carries sealed chat messages between phones over a network of nodes, the way CryptoNote nodes carry transactions. It runs beside a FrostQore node as its own program with its own port. Messages never go into a block, and consensus is unchanged.

Status: tested on one machine with several nodes. No node is running in public yet, and nobody outside the project has reviewed it.

## What comes from CryptoNote

| CryptoNote | Here |
|---|---|
| Levin frames: a 33-byte header, then the body | The same header, byte for byte. Handshake is 1001 and timed sync 1002, as in CryptoNote |
| A 16-byte network id in the handshake | `QORE-FROZEN-MSG1`, so a coin's node and a relay never mix |
| A pool of transactions, flooded to every peer | A pool of messages, flooded to every peer |
| One-time addresses: the sender makes `R = rG`, the receiver finds its own with the private view key | The same, on X25519 |
| One-byte view tags, so a wallet skips 255 of 256 outputs early | The same |

Bodies are plain fixed-size fields, not CryptoNote's portable storage. The relay does not join Monero's or any other coin's network.

## A message

Little-endian, no padding:

| Bytes | Field |
|---|---|
| 1 | version, 1 |
| 4 | expiry, Unix seconds, at most 14 days ahead |
| 32 | `R`, a public key used once |
| 1 | view tag |
| 8 | nonce |
| 4 | payload length, 1 to 262,144 |
| n | payload, sealed by the sender |

Its id is SHA3-256 of all of it. A node keeps a message until it expires, on disk, so a restart loses nothing.

**Work.** `SHA3-256("QORE-RELAY-WORK-V1" ‖ version ‖ expiry ‖ R ‖ tag ‖ SHA3-256(payload) ‖ nonce)`, read as a big-endian number from its first 8 bytes, must be at most `(2^64 − 1) / work`, where `work = 32768 × (1 + size / 4096) × (1 + remaining life in days)`, rounding down. This slows a flood. It does not stop someone with good hardware.

## Commands

| Number | Name | Request | Reply |
|---|---|---|---|
| 1001 | handshake | network id (16), protocol (4), flags (1, bit 0 = I am a node), nonce (8) | the same four, then pool id (8), newest number (8) |
| 1002 | timed sync | empty | newest number (8) |
| 2002 | messages | list of length (4) and message | one status byte each |
| 2004 | scan | after number (8), at most (2) | more (1), then headers |
| 2005 | fetch | up to 64 ids | list of length (4) and message; may be fewer, ask again |
| 2006 | subscribe | empty | empty, then 2007 for each new message |
| 2007 | new header | sent by the node | none |

A header is number (8), id (32), expiry (4), `R` (32), tag (1), payload length (4). Numbers count up in the order one node received messages, so they differ between nodes. If the pool id changes, the phone scans from 0 again.

Status: 0 stored, 1 bad, 2 expired, 3 too long a life, 4 too little work, 5 full, 6 too many from this address, wait a minute.

## How a phone uses it

1. **Send.** Make `r`, `R = rG` and the shared secret `r × (receiver's public view key)`. Take the tag and the sealing key from the secret. Do the work. Give it to any node.
2. **Receive.** Scan headers after the last number seen. For each, compute `(private view key) × R`. If the tag matches, fetch the message and try to open it.

A room has a view key of its own that its members share, so one message reaches the whole room.

## What a node can and can't see

- It can't read a message, or tell from it who sent it or who it is for.
- The node a phone talks to sees the phone's network address, when it sends, and which messages it fetches. About 1 fetch in 256 is a false match, which hides little. Someone running that node, or watching that connection, can guess who talks to whom. Using your own node, or Tor, avoids that.
- The connection itself is not encrypted yet. What it carries is.
- Any node can drop messages. Sending to two nodes run by different people covers that.
- Nodes never log addresses or requests.

## Running one

```
qore-relay DATA_DIR LISTEN_ADDR [PEER_HOST:PORT ...]
qore-relay status HOST:PORT
```

Links work both ways, so it is enough that one of two nodes lists the other. `deploy/qore-relay.service` is an example. The deploy workflow does not install it. Phones need at least one node whose port is open to the internet.

Limits per node: 512 MB of messages, 512 connections, 32 connections and 3,000 messages a minute per address.
