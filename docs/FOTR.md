# fOTR v2

fOTR v2 is FrostQore's off-the-record channel. It carries node RPC today (`fotr://HOST:PORT#FINGERPRINT` works anywhere a node address does) and is built to carry chat later. Code: `crates/qoin-fotr`, gateway: `apps/fotrgate`.

For an explicit mutual-key, loopback-only OM-REHEARSAL follower, see
[authenticated rehearsal peers](AUTHENTICATED-REHEARSAL-PEERS.md). The legacy
gateway mode does not require a client identity and may forward arbitrary
upstream RPC: do not expose that legacy mode to untrusted clients. Neither
path is independently approved production peer transport.

The fOTR in Finux (`frostit_fotr.py`) was a screen mock-up: its "tunnel ID" came from Python's `random` and its "encryption" wrapped text in brackets. v2 replaces it with working cryptography.

## How it works

1. **Hello.** The server sends its public identity: an ML-KEM-1024 key and an X25519 key. The client checks it against the pinned 32-hex fingerprint.
2. **Handshake (hybrid, deniable).** The client sends a fresh ML-KEM-1024 key, a fresh X25519 key and an encapsulation to the server's long-term key. The server answers with its own fresh keys, an encapsulation to the client's fresh key and a confirmation tag. In mutual mode the client's identity travels encrypted, so a watcher can't see who connected, and the server also encapsulates to it. The root key mixes every ML-KEM and X25519 secret with the transcript, so an attacker has to break both ML-KEM-1024 and X25519. Nothing is signed.
3. **Messages.** Each message key comes from a one-way SHA3 chain and is dropped once used (forward secrecy per message). XChaCha20 encrypts, and a separate SHA3 MAC key authenticates. Plaintext is padded to 256-byte buckets.
4. **Ratchet.** The first time a side speaks after hearing from the other, it sends a new ML-KEM-1024 key, a new X25519 key and an encapsulation to the other side's latest key, and folds the new secrets into its sending root. A thief who copies a session's keys loses access after the next exchange (post-compromise security). If both sides speak at once, the previous key is kept, so crossed messages still open.
5. **Revealed MAC keys.** Each message carries the MAC keys of the messages its sender already checked, as OTR does. After that anyone could have forged those old messages, so a transcript proves nothing.

ML-KEM-1024 keys and ciphertexts are 1,568 bytes each, so a handshake is about 6.4 KB and a ratchet step adds about 3.2 KB. One RPC (connect, ask, answer) costs about 7 KB more than plain QDEV.

## Compared with OTRv4 and OpenPGP

| | OpenPGP (RFC 9580) | OTRv4 | fOTR v2 |
|---|---|---|---|
| Survives a quantum computer | Only with the new PQC draft keys | No (Ed448, 3072-bit DH) | Yes: ML-KEM-1024 with X25519 as a hedge |
| Forward secrecy | No: one stolen key opens every old message | Yes | Yes, per message |
| Heals after a key theft | No | Yes (double ratchet) | Yes (KEM ratchet every turn) |
| Deniable | No: messages are signed | Yes, online and offline (ring-signature DAKE) | Offline only: no signatures, revealed MAC keys |
| Hides message length | No | No | Yes, 256-byte buckets |
| Hides who connected | No | Partly | Yes in mutual mode |
| Works offline / by mail | Yes | Yes, with a prekey server | Not yet: both sides must be online |
| Out-of-order messages | Not needed | Yes | Only one crossed exchange |
| Checking who you talk to | Web of trust, fingerprints | Fingerprints or the socialist millionaire protocol | Pinned fingerprints only |
| Review | Decades, many audits | Spec reviewed, implementations audited | None yet |

Where fOTR v2 is ahead: post-quantum by default, forward secrecy and healing that PGP lacks, hidden lengths and identities. Where it is behind: no prekey server for offline messages, no SMP, weaker (offline-only) deniability than OTRv4's ring-signature handshake, no group chat, and no outside review. Do not use it for anything real until it has had one.
